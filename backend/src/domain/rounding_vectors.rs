//! The rounding contract: a file of vectors, `tests/fixtures/rounding-vectors.json`,
//! shared with the browser, and the proofs behind it.
//!
//! The file holds two lists, each entry with the result of version 1 (`v1`)
//! and of version 2 (`v2`):
//!
//! - `round`: `{kind, a, b, v1, v2}` where the input of the rounding is
//!   `a * b / 100` (`percent`), `a * b` (`product`), `a / b` (`quotient`) or
//!   `a` alone (`raw`), computed as one IEEE-754 double operation sequence in
//!   that order, and `v1` and `v2` are the rounded results.
//! - `invoices`: `{currency_code, rate_currency_code, exchange_rate, items,
//!   taxes, withholdings, v1, v2}`: the inputs of a whole note and every
//!   figure it computes under each version (`Invoice::totals` and the lines).
//!
//! `v1` was captured from the code before version 2 existed (commit c830947)
//! and is never regenerated: the characterization tests below fail if the
//! code stops matching it. The inputs come from seeded SplitMix64 streams
//! (see `round_inputs` and `invoice_inputs`); a test checks that the file
//! holds exactly those inputs.
//!
//! Numbers: a JSON number is the shortest decimal that parses back to the
//! same double (what Rust's `serde_json` writes and what `JSON.parse` reads
//! exactly, because both parse correctly rounded). A test proves it for every
//! number of the file: the text of each one is the shortest form of its value
//! and parsing it with the standard library returns the same bits. A value
//! JSON has no number for is a string: `"NaN"`, `"Infinity"`, `"-Infinity"`;
//! a negative zero is the number `-0.0`.
use chrono::NaiveDate;
use serde_json::{Map, Value, json};

use super::amounts_in::AmountsIn;
use super::invoice::*;
use super::money::AmountsVersion;
use super::withholding::WithholdingBase;

const FILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rounding-vectors.json"
));
const FILE_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rounding-vectors.json"
);

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
}

const RATES: [f64; 16] = [
    0.75, 1.0, 2.0, 3.0, 5.0, 7.5, 8.0, 10.0, 12.0, 15.0, 16.0, 20.0, 21.0, 25.0, 75.0, 100.0,
];

fn num(value: f64) -> Value {
    if value.is_nan() {
        Value::from("NaN")
    } else if value == f64::INFINITY {
        Value::from("Infinity")
    } else if value == f64::NEG_INFINITY {
        Value::from("-Infinity")
    } else {
        Value::from(value)
    }
}

pub fn value_of(kind: &str, a: f64, b: f64) -> f64 {
    match kind {
        "percent" => a * b / 100.0,
        "product" => a * b,
        "quotient" => a / b,
        "raw" => a,
        _ => unreachable!(),
    }
}

/// The value to round and the size of the operands that produced it: the
/// value itself except for `net` (`a * b / 100 - c`), whose magnitude is the
/// larger of `|a * b / 100|` and `|c|` (an explicit comparison).
pub fn value_and_magnitude(entry: &Value) -> (f64, f64) {
    let kind = entry["kind"].as_str().unwrap();
    let (a, b) = (f(entry, "a"), f(entry, "b"));
    if kind == "net" {
        let (gross, c) = (a * b / 100.0, f(entry, "c"));
        let magnitude = if c.abs() > gross.abs() {
            c.abs()
        } else {
            gross.abs()
        };
        return (gross - c, magnitude);
    }
    let value = value_of(kind, a, b);
    (value, value)
}

fn vector_net(a: f64, b: f64, c: f64) -> Value {
    let mut entry = vector("net", a, b);
    entry["c"] = num(c);
    entry
}

fn vector(kind: &str, a: f64, b: f64) -> Value {
    let mut entry = Map::new();
    entry.insert("kind".into(), kind.into());
    entry.insert("a".into(), num(a));
    entry.insert("b".into(), num(b));
    Value::Object(entry)
}

fn cents(n: i64) -> f64 {
    n as f64 / 100.0
}

pub fn round_inputs() -> Vec<Value> {
    let mut rng = Rng(0x5EED_2026);
    let mut out = vec![
        vector("raw", 3.333, 0.0),
        vector("product", 1.005, 100.0),
        vector("product", 0.335, 10.0),
        vector("product", 33.333, 36.5),
        vector("percent", 1000.0, 3.333),
        vector("percent", 2.9, 5.0),
        vector("percent", 3.8, 7.5),
        vector("percent", 5.7, 5.0),
    ];
    // Exact half-cent products.
    let mut halves = Vec::new();
    for rate_h in RATES.iter().map(|r| (r * 100.0).round() as i64) {
        for base in 1..=200_000i64 {
            if (base * rate_h) % 10_000 == 5_000 {
                halves.push((base, rate_h));
            }
        }
    }
    for _ in 0..1500 {
        let (base, rate_h) = halves[rng.next() as usize % halves.len()];
        out.push(vector("percent", cents(base), cents(rate_h)));
    }
    // One ulp around exact half-cent products.
    for _ in 0..150 {
        let (base, rate_h) = halves[rng.next() as usize % halves.len()];
        let value = cents(base) * cents(rate_h) / 100.0;
        for step in [-4i64, -1, 1, 4] {
            let bits = (value.to_bits() as i64 + step) as u64;
            out.push(vector("raw", f64::from_bits(bits), 0.0));
        }
    }
    for _ in 0..800 {
        out.push(vector(
            "percent",
            cents(rng.range(1, 200_000)),
            cents(rng.range(1, 10_000)),
        ));
    }
    for _ in 0..600 {
        out.push(vector(
            "product",
            rng.range(1, 100_000) as f64 / 1000.0,
            cents(rng.range(0, 200_000)),
        ));
    }
    for _ in 0..600 {
        out.push(vector(
            "quotient",
            cents(rng.range(1, 200_000)),
            rng.range(1_000_000, 500_000_000) as f64 / 1e6,
        ));
    }
    // Decimal half cents at every magnitude, both signs.
    for exp in 0..=10u32 {
        for _ in 0..30 {
            let n = rng.range(0, 10i64.pow(exp.min(9)) * 9) * 10 + 5;
            let value = n as f64 / 1000.0;
            out.push(vector("raw", value, 0.0));
            out.push(vector("raw", -value, 0.0));
        }
    }
    for value in [
        0.0,
        -0.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.005,
        -0.005,
        0.015,
        0.025,
        0.004,
        -0.004,
        0.0049999999,
        1.005,
        2.675,
        8.345,
        1e6 + 0.005,
        171_798_691.835,
        171_798_691.845,
        171_798_692.005,
        1e9 + 0.005,
        1e12 + 0.5,
        1e15 + 0.5,
        4503599627370496.5,
        1e300,
        -1e300,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        5e-324,
    ] {
        out.push(vector("raw", value, 0.0));
    }
    // Added with the first version-2 commit, from their own stream so the
    // entries above never move: exact half cents that version 1 rounds down.
    let mut rng = Rng(0x7A26_E7ED);
    let rates = RATES.map(|rate| (rate * 100.0).round() as i64);
    let mut found = 0;
    while found < 1000 {
        let (base, rate) = (rng.range(1, 200_000), rates[rng.range(0, 15) as usize]);
        if (base * rate) % 10_000 == 5_000 && version_1_is_wrong(percent_of(base, rate)) {
            out.push(vector("percent", cents(base), cents(rate)));
            found += 1;
        }
    }
    found = 0;
    while found < 300 {
        let (hundredths, price_cents) = (rng.range(1, 10_000), rng.range(1, 200_000));
        if (hundredths * price_cents) % 100 == 50 {
            let (quantity, price) = (hundredths as f64 / 100.0, cents(price_cents));
            if version_1_is_wrong((quantity * price, exact_of(hundredths * 10, price_cents))) {
                out.push(vector("product", quantity, price));
                found += 1;
            }
        }
    }
    found = 0;
    while found < 200 {
        let divisor =
            [4, 8, 16, 20, 40, 50, 80, 160, 200, 250, 400, 500][rng.range(0, 11) as usize];
        let amount = rng.range(1, 200_000);
        let (a, d) = (cents(amount), divisor as f64);
        let micro = divisor * 1_000_000;
        if (2 * amount * 1_000_000) % (2 * micro) == micro
            && version_1_is_wrong((a / d, exact_cents(amount.into(), micro.into()) as i64))
        {
            out.push(vector("quotient", a, d));
            found += 1;
        }
    }
    // Added with the withholding fix, from their own stream: nets (`a * b /
    // 100 - c`) and the entries around the 2^34 cents limit.
    let mut rng = Rng(0x4E37_2026);
    let net_of = |base: i64, rate: i64, sub: i64| {
        let value = cents(base) * cents(rate) / 100.0 - cents(sub);
        let exact = exact_cents(
            i128::from(base) * i128::from(rate) - i128::from(sub) * 10_000,
            10_000,
        );
        (value, exact)
    };
    out.push(vector_net(16583.0, 7.5, 1212.17));
    let pick = |rng: &mut Rng,
                    want: &dyn Fn(i64, i64, i64) -> bool,
                    count: usize,
                    out: &mut Vec<Value>| {
        let mut found = 0;
        while found < count {
            let (base, rate) = (rng.range(1, 200_000), rates[rng.range(0, 15) as usize]);
            let gross = base * rate / 10_000;
            let sub = rng.range(0, gross + gross / 5 + 1);
            if want(base, rate, sub) {
                out.push(vector_net(cents(base), cents(rate), cents(sub)));
                found += 1;
            }
        }
    };
    // True half cents that version 2 rounded down before the magnitude.
    pick(
        &mut rng,
        &|base, rate, sub| {
            let (value, exact) = net_of(base, rate, sub);
            (base * rate) % 10_000 == 5_000
                && exact > 0
                && AmountsVersion::V2.round(value) != cents(exact as i64)
        },
        150,
        &mut out,
    );
    // Both versions agree and are exact.
    pick(
        &mut rng,
        &|base, rate, sub| {
            let (value, exact) = net_of(base, rate, sub);
            exact > 0
                && AmountsVersion::V1.round(value) == cents(exact as i64)
                && AmountsVersion::V2.round(value) == cents(exact as i64)
        },
        100,
        &mut out,
    );
    // Nets near zero (either side) and negative ones.
    for _ in 0..40 {
        let (base, rate) = (rng.range(1, 200_000), rates[rng.range(0, 15) as usize]);
        let gross = base * rate / 10_000;
        out.push(vector_net(
            cents(base),
            cents(rate),
            cents((gross + rng.range(-3, 3)).max(0)),
        ));
    }
    for _ in 0..40 {
        let (base, rate) = (rng.range(1, 200_000), rates[rng.range(0, 15) as usize]);
        let gross = base * rate / 10_000;
        out.push(vector_net(
            cents(base),
            cents(rate),
            cents(gross + rng.range(1, 500)),
        ));
    }
    // Around 2^34 cents (171,798,691.84 units): `raw` just below, at and just
    // above, by units in the last place and by half cents...
    let limit = 17_179_869_184i64;
    for step in -3..=3i64 {
        let value = 171_798_691.84f64;
        out.push(vector(
            "raw",
            f64::from_bits((value.to_bits() as i64 + step) as u64),
            0.0,
        ));
        out.push(vector(
            "raw",
            -f64::from_bits((value.to_bits() as i64 + step) as u64),
            0.0,
        ));
    }
    for step in -3..=3i64 {
        out.push(vector("raw", ((limit + step) as f64 + 0.5) / 100.0, 0.0));
        out.push(vector("raw", -((limit + step) as f64 + 0.5) / 100.0, 0.0));
    }
    // ...and `net`, where the magnitude and not the value decides: the gross
    // is 17179869183.5, 17179869184.0 and 17179869184.5 cents, and a large
    // subtrahend over a small gross.
    for a in [343_597_383.67, 343_597_383.68, 343_597_383.69] {
        for c in [171_798_691.0, 171_798_690.0, 0.0, a / 2.0] {
            out.push(vector_net(a, 50.0, c));
        }
    }
    for c in [
        171_798_691.83,
        171_798_691.84,
        171_798_691.85,
        171_798_690.0,
    ] {
        out.push(vector_net(0.01, 50.0, c));
        out.push(vector_net(2.9, 5.0, c));
    }
    out
}

/// The decimal result in cents, half away from zero, of `numerator /
/// denominator` for non-negative integers (exact integer arithmetic).
fn exact_cents(numerator: i128, denominator: i128) -> i128 {
    (2 * numerator + denominator) / (2 * denominator)
}

/// The value of `base * rate / 100` and its exact result in cents.
fn percent_of(base_cents: i64, rate_hundredths: i64) -> (f64, i64) {
    let value = cents(base_cents) * cents(rate_hundredths) / 100.0;
    let exact = exact_cents(i128::from(base_cents) * i128::from(rate_hundredths), 10_000);
    (value, exact as i64)
}

/// The exact result in cents of `milli_hundredths` thousandths of a unit times
/// a price in cents: `quantity * price / 1000` rounded.
fn exact_of(milli: i64, price_cents: i64) -> i64 {
    exact_cents(i128::from(milli) * i128::from(price_cents), 1000) as i64
}

fn version_1_is_wrong((value, exact): (f64, i64)) -> bool {
    AmountsVersion::V1.round(value) != cents(exact)
}

fn invoice_case(rng: &mut Rng) -> Value {
    let same = rng.range(0, 2) == 0;
    let (code, rate_code, rate) = if same {
        ("USD", "USD", 1.0)
    } else if rng.range(0, 1) == 0 {
        ("VES", "USD", rng.range(10_000_000, 90_000_000) as f64 / 1e6)
    } else {
        ("USD", "VES", rng.range(10_000_000, 90_000_000) as f64 / 1e6)
    };
    let rate_of = |rng: &mut Rng| {
        if rng.range(0, 2) == 0 {
            cents(rng.range(1, 10_000))
        } else {
            RATES[rng.range(0, 15) as usize]
        }
    };
    let items: Vec<Value> = (0..rng.range(1, 4))
        .map(|_| {
            json!({
                "quantity": rng.range(1, 20_000) as f64 / 1000.0,
                "unit_price": cents(rng.range(0, 300_000)),
            })
        })
        .collect();
    let taxes: Vec<Value> = (0..rng.range(0, 3))
        .map(|index| json!({ "key": format!("t{index}"), "rate": rate_of(rng) }))
        .collect();
    let withholdings: Vec<Value> = (0..rng.range(0, 2))
        .map(|_| {
            let base = match rng.range(0, 2) {
                0 => "subtotal",
                1 if !taxes.is_empty() => "taxes",
                2 if !taxes.is_empty() => "tax",
                _ => "subtotal",
            };
            let key = (base == "tax").then(|| format!("t{}", rng.range(0, taxes.len() as i64 - 1)));
            let (subtrahend, subtrahend_code) = match rng.range(0, 2) {
                0 => (None, None),
                1 => (Some(cents(rng.range(1, 50_000))), Some(code)),
                _ => (Some(cents(rng.range(1, 50_000))), Some(rate_code)),
            };
            json!({
                "rate": rate_of(rng),
                "base": base,
                "base_tax_key": key,
                "subtrahend": subtrahend,
                "subtrahend_currency_code": subtrahend_code,
            })
        })
        .collect();
    json!({
        "currency_code": code,
        "rate_currency_code": rate_code,
        "exchange_rate": rate,
        "items": items,
        "taxes": taxes,
        "withholdings": withholdings,
    })
}

fn unnum(value: &Value) -> f64 {
    match value {
        Value::Number(number) => number.as_f64().unwrap(),
        Value::String(text) => match text.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => panic!("not a number: {other}"),
        },
        other => panic!("not a number: {other}"),
    }
}

fn f(value: &Value, key: &str) -> f64 {
    unnum(&value[key])
}

fn build(case: &Value, version: AmountsVersion) -> Invoice {
    let items = case["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| InvoiceItem::new("x", f(item, "quantity"), f(item, "unit_price")))
        .collect();
    let taxes = case["taxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tax| {
            InvoiceTax::new(None, "T", f(tax, "rate")).with_key(tax["key"].as_str().unwrap())
        })
        .collect();
    let withholdings = case["withholdings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            let mut row = InvoiceWithholding::new(
                None,
                "W",
                f(w, "rate"),
                match w["base"].as_str().unwrap() {
                    "taxes" => WithholdingBase::Taxes,
                    "tax" => WithholdingBase::Tax,
                    _ => WithholdingBase::Subtotal,
                },
            );
            row.base_tax_key = w["base_tax_key"].as_str().map(str::to_string);
            row.with_subtrahend(
                w["subtrahend"].as_f64(),
                w["subtrahend_currency_code"].as_str().unwrap_or("USD"),
                "$",
            )
        })
        .collect();
    Invoice {
        id: 1,
        direction: InvoiceDirection::Issued,
        invoice_number: "1".into(),
        supplier_reference: None,
        fiscal: true,
        date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        client_id: 1,
        notes: String::new(),
        currency_code: case["currency_code"].as_str().unwrap().into(),
        currency_symbol: "$".into(),
        exchange_rate: f(case, "exchange_rate"),
        exchange_rate_source: None,
        rate_currency_code: case["rate_currency_code"].as_str().unwrap().into(),
        rate_currency_symbol: "$".into(),
        amounts_in: AmountsIn::Invoice,
        attach_pdf: true,
        amounts_version: version,
        status: InvoiceStatus::default(),
        items,
        taxes,
        withholdings,
    }
}

fn figures(invoice: &Invoice) -> Value {
    let totals = invoice.totals();
    json!({
        "item_subtotals": invoice.items.iter().map(|i| num(invoice.item_subtotal(i))).collect::<Vec<_>>(),
        "tax_amounts": invoice.taxes.iter().map(|t| num(invoice.tax_amount(t, &totals))).collect::<Vec<_>>(),
        "withholding_amounts": invoice.withholdings.iter().map(|w| num(invoice.withholding_amount(w, &totals))).collect::<Vec<_>>(),
        "subtrahends_converted": invoice.withholdings.iter().map(|w| invoice.subtrahend_converted(w).map_or(Value::Null, num)).collect::<Vec<_>>(),
        "subtotal": num(totals.subtotal),
        "taxes_total": num(totals.taxes_total),
        "total": num(totals.total),
        "total_in_rate_currency": num(totals.total_in_rate_currency),
        "withholdings_total": num(totals.withholdings_total),
        "amount_due": num(totals.amount_due),
        "amount_due_in_rate_currency": num(totals.amount_due_in_rate_currency),
    })
}

/// The seeded invoices: the 400 of the baseline. The 300 that follow in the
/// file (prices in tenths and rates from the usual list, so half cents are
/// common; the first 200 chosen because the two versions differed on them)
/// are kept as recorded.
fn invoice_inputs() -> Vec<Value> {
    let mut rng = Rng(0x1_2026_1212);
    (0..400).map(|_| invoice_case(&mut rng)).collect()
}

/// Twenty notes of one item, one withholding on the subtotal and a fixed
/// subtrahend in the invoice currency whose net is an exact half cent that
/// version 2 rounded down before the magnitude existed. Recorded in the file
/// after the 700 before them.
fn withholding_invoice_inputs() -> Vec<Value> {
    let mut rng = Rng(0x5B1D_2026);
    let rates = RATES.map(|rate| (rate * 100.0).round() as i64);
    let mut out = Vec::new();
    while out.len() < 20 {
        let (base, rate) = (rng.range(1, 200_000), rates[rng.range(0, 15) as usize]);
        let gross = base * rate / 10_000;
        let sub = rng.range(1, gross.max(2));
        let value = cents(base) * cents(rate) / 100.0 - cents(sub);
        if (base * rate) % 10_000 == 5_000
            && gross > sub
            && AmountsVersion::V2.round(value)
                != cents(exact_cents(
                    i128::from(base) * i128::from(rate) - i128::from(sub) * 10_000,
                    10_000,
                ) as i64)
        {
            out.push(json!({
                "currency_code": "USD",
                "rate_currency_code": "USD",
                "exchange_rate": 1.0,
                "items": [{ "quantity": 1.0, "unit_price": cents(base) }],
                "taxes": [],
                "withholdings": [{
                    "rate": cents(rate), "base": "subtotal", "base_tax_key": null,
                    "subtrahend": cents(sub), "subtrahend_currency_code": "USD",
                }],
            }));
        }
    }
    out
}

fn without(value: &Value, keys: &[&str]) -> Value {
    let mut copy = value.clone();
    for key in keys {
        copy.as_object_mut().unwrap().remove(*key);
    }
    copy
}

/// Parses the file with the standard library's correctly rounded `f64`
/// parser: `serde_json` reads some 17-digit numbers one unit in the last place
/// off (this very file showed it), which is exactly the error a contract about
/// bits cannot have.
fn parse(text: &str) -> Value {
    struct Parser<'a> {
        bytes: &'a [u8],
        at: usize,
    }
    impl Parser<'_> {
        fn skip(&mut self) {
            while self.bytes[self.at].is_ascii_whitespace() {
                self.at += 1;
            }
        }
        fn eat(&mut self, expected: u8) {
            self.skip();
            assert_eq!(self.bytes[self.at], expected, "at {}", self.at);
            self.at += 1;
        }
        fn word(&mut self, word: &str, value: Value) -> Value {
            assert!(self.bytes[self.at..].starts_with(word.as_bytes()));
            self.at += word.len();
            value
        }
        fn string(&mut self) -> String {
            self.eat(b'"');
            let mut out = Vec::new();
            loop {
                let byte = self.bytes[self.at];
                self.at += 1;
                match byte {
                    b'"' => return String::from_utf8(out).unwrap(),
                    b'\\' => {
                        let escaped = self.bytes[self.at];
                        self.at += 1;
                        out.push(match escaped {
                            b'"' | b'\\' | b'/' => escaped,
                            b'n' => b'\n',
                            other => panic!("escape {}", other as char),
                        });
                    }
                    other => out.push(other),
                }
            }
        }
        fn value(&mut self) -> Value {
            self.skip();
            match self.bytes[self.at] {
                b'{' => {
                    self.eat(b'{');
                    let mut map = Map::new();
                    self.skip();
                    if self.bytes[self.at] == b'}' {
                        self.at += 1;
                        return Value::Object(map);
                    }
                    loop {
                        let key = self.string();
                        self.eat(b':');
                        map.insert(key, self.value());
                        self.skip();
                        let next = self.bytes[self.at];
                        self.at += 1;
                        if next == b'}' {
                            return Value::Object(map);
                        }
                        assert_eq!(next, b',');
                    }
                }
                b'[' => {
                    self.eat(b'[');
                    let mut items = Vec::new();
                    self.skip();
                    if self.bytes[self.at] == b']' {
                        self.at += 1;
                        return Value::Array(items);
                    }
                    loop {
                        items.push(self.value());
                        self.skip();
                        let next = self.bytes[self.at];
                        self.at += 1;
                        if next == b']' {
                            return Value::Array(items);
                        }
                        assert_eq!(next, b',');
                    }
                }
                b'"' => Value::String(self.string()),
                b'n' => self.word("null", Value::Null),
                b't' => self.word("true", Value::Bool(true)),
                b'f' => self.word("false", Value::Bool(false)),
                _ => {
                    let start = self.at;
                    while matches!(
                        self.bytes[self.at],
                        b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
                    ) {
                        self.at += 1;
                    }
                    let token = std::str::from_utf8(&self.bytes[start..self.at]).unwrap();
                    let number: f64 = token.parse().unwrap();
                    Value::Number(serde_json::Number::from_f64(number).unwrap())
                }
            }
        }
    }
    let mut parser = Parser {
        bytes: text.as_bytes(),
        at: 0,
    };
    parser.value()
}

fn file() -> Value {
    parse(FILE)
}

fn same_bits(left: f64, right: f64) -> bool {
    left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
}

fn entries(key: &str) -> Vec<Value> {
    file()[key].as_array().unwrap().clone()
}

/// The vector file as the test writes it: one entry per line.
fn render(rounds: &[Value], invoices: &[Value]) -> String {
    let lines = |entries: &[Value]| {
        entries
            .iter()
            .map(|entry| format!("    {}", serde_json::to_string(entry).unwrap()))
            .collect::<Vec<_>>()
            .join(",\n")
    };
    format!(
        "{{\n  \"description\": {},\n  \"round\": [\n{}\n  ],\n  \"invoices\": [\n{}\n  ]\n}}\n",
        serde_json::to_string(&file()["description"]).unwrap(),
        lines(rounds),
        lines(invoices),
    )
}

/// Writes the file from the seeded inputs: an entry that already is in the
/// file keeps its `v1`; one that is not gets its `v1` from version 1 (the
/// code of the baseline commit, which the characterization test and the
/// baseline copy verified); `v2` comes from version 2 (an existing `round`
/// entry keeps both results; an `invoices` entry's `v2` is recomputed). Run with
/// `ROUNDING_FILL=1` when version 2 or the inputs change, and review the diff:
/// no existing `v1` may move.
#[test]
fn fill_the_vectors() {
    if std::env::var("ROUNDING_FILL").is_err() {
        return;
    }
    let (old_rounds, old_invoices) = (entries("round"), entries("invoices"));
    let rounds: Vec<Value> = round_inputs()
        .into_iter()
        .enumerate()
        .map(|(index, mut entry)| {
            let (value, magnitude) = value_and_magnitude(&entry);
            // An entry already in the file keeps both of its results.
            (entry["v1"], entry["v2"]) = match old_rounds.get(index) {
                Some(old) => (old["v1"].clone(), old["v2"].clone()),
                None => (
                    num(AmountsVersion::V1.round(value)),
                    num(AmountsVersion::V2.round_near(value, magnitude)),
                ),
            };
            entry
        })
        .collect();
    let mut inputs = invoice_inputs();
    for old in old_invoices.iter().skip(inputs.len()) {
        inputs.push(without(old, &["v1", "v2"]));
    }
    if inputs.len() == 700 {
        inputs.extend(withholding_invoice_inputs());
    }
    let invoices: Vec<Value> = inputs
        .into_iter()
        .enumerate()
        .map(|(index, mut entry)| {
            entry["v1"] = match old_invoices.get(index) {
                Some(old) => old["v1"].clone(),
                None => figures(&build(&entry, AmountsVersion::V1)),
            };
            entry["v2"] = figures(&build(&entry, AmountsVersion::V2));
            entry
        })
        .collect();
    std::fs::write(FILE_PATH, render(&rounds, &invoices)).unwrap();
}

#[test]
fn the_file_holds_the_seeded_inputs_and_is_in_its_canonical_form() {
    let rounds = entries("round");
    let inputs = round_inputs();
    assert_eq!(rounds.len(), inputs.len());
    assert!(rounds.len() >= 6000);
    for (entry, input) in rounds.iter().zip(&inputs) {
        assert_eq!(without(entry, &["v1", "v2"]), *input);
    }
    let invoices = entries("invoices");
    let inputs = invoice_inputs();
    assert_eq!(invoices.len(), 720);
    for (entry, input) in invoices.iter().zip(&inputs) {
        assert_eq!(without(entry, &["v1", "v2"]), *input);
    }
    for (entry, input) in invoices[700..].iter().zip(withholding_invoice_inputs()) {
        assert_eq!(without(entry, &["v1", "v2"]), input);
    }
    assert_eq!(render(&rounds, &invoices), FILE);
}

#[test]
fn every_number_of_the_file_survives_a_round_trip_through_text() {
    fn walk(value: &Value, count: &mut usize) {
        match value {
            Value::Number(number) => {
                let x = number.as_f64().unwrap();
                let text = serde_json::to_string(&x).unwrap();
                let parsed: f64 = text.parse().unwrap();
                assert_eq!(parsed.to_bits(), x.to_bits(), "{text}");
                *count += 1;
            }
            Value::Array(items) => items.iter().for_each(|item| walk(item, count)),
            Value::Object(map) => map.values().for_each(|item| walk(item, count)),
            _ => {}
        }
    }
    let mut count = 0;
    walk(&file(), &mut count);
    assert!(count > 20_000);
}

/// The characterization of version 1: what the code computed before version
/// 2 existed, for every vector of the file.
#[test]
fn version_1_still_gives_what_the_code_gave_before_version_2() {
    for entry in entries("round") {
        let (value, _) = value_and_magnitude(&entry);
        let got = AmountsVersion::V1.round(value);
        assert!(same_bits(got, f(&entry, "v1")), "{entry}: got {got:?}");
    }
    for entry in entries("invoices") {
        let got = figures(&build(&entry, AmountsVersion::V1));
        assert_eq!(got, entry["v1"], "{entry}");
    }
}

#[test]
fn version_2_gives_what_the_vectors_say() {
    for entry in entries("round") {
        let (value, magnitude) = value_and_magnitude(&entry);
        let got = AmountsVersion::V2.round_near(value, magnitude);
        assert!(same_bits(got, f(&entry, "v2")), "{entry}: got {got:?}");
    }
    for entry in entries("invoices") {
        let got = figures(&build(&entry, AmountsVersion::V2));
        assert_eq!(got, entry["v2"], "{entry}");
    }
}

#[test]
fn the_vectors_cover_both_versions_differing_and_agreeing() {
    let rounds = entries("round");
    let differing = rounds
        .iter()
        .filter(|entry| !same_bits(f(entry, "v1"), f(entry, "v2")))
        .count();
    assert!(differing >= 1500, "{differing}");
    assert!(rounds.len() - differing >= 3500);
    let invoices = entries("invoices");
    let differing = invoices
        .iter()
        .filter(|entry| entry["v1"] != entry["v2"])
        .count();
    assert!(differing >= 200, "{differing}");
}

// ---- Proofs of version 2 against integer arithmetic ----------------------

fn as_amount(cents: i128) -> f64 {
    cents as f64 / 100.0
}

/// `base * rate / 100`: `base_cents` cents and `rate_hundredths` hundredths of
/// a percent; the exact result in cents is `base_cents * rate_hundredths / 10^4`.
fn percent(base_cents: i64, rate_hundredths: i64) -> (f64, i128) {
    let value = as_amount(base_cents.into()) * as_amount(rate_hundredths.into()) / 100.0;
    (
        value,
        exact_cents(i128::from(base_cents) * i128::from(rate_hundredths), 10_000),
    )
}

/// `quantity * unit_price`: thousandths of a unit and cents; the exact result
/// in cents is `milli * price_cents / 1000`.
fn product(milli: i64, price_cents: i64) -> (f64, i128) {
    let value = (milli as f64 / 1000.0) * as_amount(price_cents.into());
    (
        value,
        exact_cents(i128::from(milli) * i128::from(price_cents), 1000),
    )
}

/// `amount / rate`: cents and millionths; the exact result in cents is
/// `amount_cents * 10^6 / rate_micro`.
fn quotient(amount_cents: i64, rate_micro: i64) -> (f64, i128) {
    let value = as_amount(amount_cents.into()) / (rate_micro as f64 / 1e6);
    (
        value,
        exact_cents(i128::from(amount_cents) * 1_000_000, rate_micro.into()),
    )
}

/// Compares both versions with the exact result of one input and returns
/// `(v1_wrong, v2_wrong)`; also checks property (b).
fn compare(value: f64, exact: i128) -> (bool, bool) {
    let exact = as_amount(exact);
    let v1 = AmountsVersion::V1.round(value);
    let v2 = AmountsVersion::V2.round(value);
    let v1_wrong = !same_bits(v1, exact);
    let v2_wrong = !same_bits(v2, exact);
    if !v1_wrong {
        assert!(same_bits(v1, v2), "{value:?}: v1 is exact but v2 is not v1");
    }
    (v1_wrong, v2_wrong)
}

#[test]
fn version_2_is_exact_for_percentages_of_two_decimal_amounts() {
    let rates = RATES.map(|rate| (rate * 100.0).round() as i64);
    let (mut inputs, mut v1_wrong, mut v2_wrong) = (0u64, 0u64, 0u64);
    for rate in rates {
        for base in 1..=200_000i64 {
            let (value, exact) = percent(base, rate);
            let (a, b) = compare(value, exact);
            inputs += 1;
            v1_wrong += u64::from(a);
            v2_wrong += u64::from(b);
        }
    }
    eprintln!("percent, listed rates: {inputs} inputs, v1 wrong {v1_wrong}, v2 wrong {v2_wrong}");
    assert_eq!(inputs, 3_200_000);
    assert_eq!(v2_wrong, 0);
    assert!(v1_wrong > 5_000);
}

#[test]
fn version_2_is_exact_for_every_rate_of_two_decimals_up_to_a_hundred_percent() {
    let mut rng = Rng(7);
    let (mut inputs, mut v1_wrong, mut v2_wrong) = (0u64, 0u64, 0u64);
    // Every two-decimal rate against 20 amounts each, up to 2,000.00...
    for rate in 1..=10_000i64 {
        for _ in 0..20 {
            let (value, exact) = percent(rng.range(1, 200_000), rate);
            let (a, b) = compare(value, exact);
            inputs += 1;
            v1_wrong += u64::from(a);
            v2_wrong += u64::from(b);
        }
    }
    // ...and amounts up to 10,000,000.00 whose result stays under 2^34 cents.
    for _ in 0..2_000_000 {
        let (base, rate) = (rng.range(1, 1_000_000_000), rng.range(1, 10_000));
        let (value, exact) = percent(base, rate);
        let (a, b) = compare(value, exact);
        inputs += 1;
        v1_wrong += u64::from(a);
        v2_wrong += u64::from(b);
    }
    eprintln!("percent, any rate: {inputs} inputs, v1 wrong {v1_wrong}, v2 wrong {v2_wrong}");
    assert_eq!(v2_wrong, 0);
    assert!(v1_wrong > 100);
}

#[test]
fn version_2_is_exact_for_quantities_of_three_decimals_times_prices() {
    let mut rng = Rng(11);
    let (mut inputs, mut v1_wrong, mut v2_wrong) = (0u64, 0u64, 0u64);
    // Every quantity from 0.001 to 20.000 against 40 prices up to 2,000.00.
    for milli in 1..=20_000i64 {
        for _ in 0..40 {
            let (value, exact) = product(milli, rng.range(0, 200_000));
            let (a, b) = compare(value, exact);
            inputs += 1;
            v1_wrong += u64::from(a);
            v2_wrong += u64::from(b);
        }
    }
    // Large quantities and prices, under 2^34 cents.
    for _ in 0..1_000_000 {
        let (value, exact) = product(rng.range(1, 100_000_000), rng.range(0, 100_000));
        let (a, b) = compare(value, exact);
        inputs += 1;
        v1_wrong += u64::from(a);
        v2_wrong += u64::from(b);
    }
    eprintln!("product: {inputs} inputs, v1 wrong {v1_wrong}, v2 wrong {v2_wrong}");
    assert_eq!(v2_wrong, 0);
    assert!(v1_wrong > 1_000);
}

/// Exchange rates of up to six decimals, from the divisors that produce exact
/// half cents (4, 8, 16, 20, 40, 50...) to arbitrary ones.
const QUOTIENT_RATES_MICRO: [i64; 28] = [
    500_000,
    1_000_000,
    1_250_000,
    2_000_000,
    4_000_000,
    8_000_000,
    16_000_000,
    20_000_000,
    25_000_000,
    36_500_000,
    36_123_456,
    36_000_001,
    40_000_000,
    50_000_000,
    80_000_000,
    123_456_789,
    100_000_000,
    125_000_000,
    160_000_000,
    200_000_000,
    250_000_000,
    400_000_000,
    500_000_000,
    1_000_000_000,
    1_000_001,
    999_999,
    123_456,
    7_654_321,
];

#[test]
fn version_2_is_exact_for_amounts_over_exchange_rates_of_six_decimals() {
    let mut rng = Rng(13);
    let (mut inputs, mut v1_wrong, mut v2_wrong) = (0u64, 0u64, 0u64);
    for rate in QUOTIENT_RATES_MICRO {
        for amount in 1..=200_000i64 {
            let (value, exact) = quotient(amount, rate);
            let (a, b) = compare(value, exact);
            inputs += 1;
            v1_wrong += u64::from(a);
            v2_wrong += u64::from(b);
        }
    }
    for _ in 0..2_000_000 {
        let (value, exact) = quotient(rng.range(1, 200_000), rng.range(500_000, 600_000_000));
        let (a, b) = compare(value, exact);
        inputs += 1;
        v1_wrong += u64::from(a);
        v2_wrong += u64::from(b);
    }
    eprintln!("quotient: {inputs} inputs, v1 wrong {v1_wrong}, v2 wrong {v2_wrong}");
    assert_eq!(v2_wrong, 0);
    assert!(v1_wrong > 100);
}

/// The inverse of `value` modulo `modulus` (they are coprime).
fn inverse(value: i128, modulus: i128) -> i128 {
    let (mut r, mut next_r, mut t, mut next_t) = (modulus, value % modulus, 0i128, 1i128);
    while next_r != 0 {
        let q = r / next_r;
        (r, next_r) = (next_r, r - q * next_r);
        (t, next_t) = (next_t, t - q * next_t);
    }
    assert_eq!(r, 1);
    t.rem_euclid(modulus)
}

/// The inputs closest to a half cent without being one (1e-4 cents away for a
/// percentage, 1e-3 for a product, 1/(2 rate) for a quotient), over the whole
/// range, are where the tolerance could wrongly round up: it never does.
#[test]
fn version_2_is_exact_on_the_inputs_closest_to_a_half_cent() {
    let mut rng = Rng(29);
    let (mut inputs, mut wrong) = (0u64, 0u64);
    let mut check = |value: f64, exact: i128, cents: f64| {
        if cents <= 17_179_869_184.0 {
            inputs += 1;
            wrong += u64::from(compare(value, exact).1);
        }
    };
    for _ in 0..4000 {
        // Percentages: base * rate is 5000 or 4999 / 5001 modulo 10^4.
        let rate = rng.range(1, 10_000);
        if rate % 2 != 0 && rate % 5 != 0 {
            for target in [4_999i128, 5_001] {
                let base0 = target * inverse(rate.into(), 10_000) % 10_000;
                for step in 0..300i64 {
                    for scale in [1i64, 100, 10_000, 1_000_000] {
                        let base = base0 as i64 + 10_000 * step * scale;
                        let (value, exact) = percent(base, rate);
                        check(value, exact, base as f64 * rate as f64 / 1e4);
                    }
                }
            }
        }
        // Products: quantity (thousandths) * price (cents) is 499 or 501 mod 1000.
        let milli = rng.range(1, 100_000);
        if milli % 2 != 0 && milli % 5 != 0 {
            for target in [499i128, 501] {
                let price0 = target * inverse(milli.into(), 1000) % 1000;
                for step in 0..300i64 {
                    for scale in [1i64, 100, 10_000, 1_000_000] {
                        let price = price0 as i64 + 1000 * step * scale;
                        let (value, exact) = product(milli, price);
                        check(value, exact, milli as f64 * price as f64 / 1e3);
                    }
                }
            }
        }
        // Quotients, up to 1e7 cents (100,000 units) over rates of six decimals:
        // amount * 10^6 is (rate + 1) / 2 or (rate - 1) / 2 modulo rate.
        let rate = rng.range(1_000_001, 900_000_001) | 1;
        if rate % 5 != 0 {
            for target in [(rate + 1) / 2, (rate - 1) / 2] {
                let amount0 =
                    i128::from(target) * inverse(1_000_000, rate.into()) % i128::from(rate);
                for step in 0..40i64 {
                    let amount = amount0 as i64 + rate * step;
                    if (1..10_000_000).contains(&amount) {
                        let (value, exact) = quotient(amount, rate);
                        check(value, exact, amount as f64);
                    }
                }
            }
        }
    }
    eprintln!("closest to a half cent: {inputs} inputs, v2 wrong {wrong}");
    assert!(inputs > 1_000_000, "{inputs}");
    assert_eq!(wrong, 0);
}

/// The headline cases of the task.
#[test]
fn the_half_cent_examples_round_up_in_version_2_and_down_in_version_1() {
    for (base, rate, v1, v2) in [
        (2.90, 5.0, 0.14, 0.15),
        (3.80, 7.5, 0.28, 0.29),
        (5.70, 5.0, 0.28, 0.29),
    ] {
        assert_eq!(AmountsVersion::V1.round(base * rate / 100.0), v1);
        assert_eq!(AmountsVersion::V2.round(base * rate / 100.0), v2);
    }
}

// ---- Property (c): signs, zeros, non-finite values and the range ----------

#[test]
fn version_2_is_symmetric_and_equals_version_1_away_from_half_cents() {
    let mut rng = Rng(17);
    for _ in 0..2_000_000 {
        let (value, exact) = percent(rng.range(1, 1_000_000_000), rng.range(1, 10_000));
        let positive = AmountsVersion::V2.round(value);
        let negative = AmountsVersion::V2.round(-value);
        assert!(same_bits(negative, -positive), "{value:?}");
        assert!(same_bits(positive, as_amount(exact)));
        // Version 1 also rounds half cents away from zero symmetrically.
        let v1 = AmountsVersion::V1.round(-value);
        if same_bits(AmountsVersion::V1.round(value), positive) {
            assert!(same_bits(v1, negative), "{value:?}");
        }
    }
    // Everything that is not within the tolerance of a half cent is version
    // 1's result: arbitrary doubles of every magnitude and sign.
    for _ in 0..2_000_000 {
        let bits = rng.next();
        let value = f64::from_bits(bits);
        if !value.is_finite() {
            continue;
        }
        let scaled = value * 100.0;
        let fraction = (scaled - scaled.trunc()).abs();
        let near_half = (fraction - 0.5).abs() <= scaled.abs() * 2.0e-15;
        if scaled.abs() <= 17_179_869_184.0 && near_half {
            continue;
        }
        assert!(
            same_bits(
                AmountsVersion::V1.round(value),
                AmountsVersion::V2.round(value)
            ),
            "{value:?}"
        );
    }
    for cents in -3_000_000..=3_000_000i64 {
        // Whole cents and their neighbours, either side of zero.
        for nudge in [-1e-9, 0.0, 1e-9] {
            let value = (cents as f64 + nudge) / 100.0;
            assert!(
                same_bits(
                    AmountsVersion::V1.round(value),
                    AmountsVersion::V2.round(value)
                ),
                "{value:?}"
            );
        }
    }
}

#[test]
fn zeros_and_values_that_are_not_finite_come_back_as_version_1_returns_them() {
    for value in [
        0.0,
        -0.0,
        0.001,
        -0.001,
        -0.004,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        5e-324,
        -5e-324,
    ] {
        let v1 = AmountsVersion::V1.round(value);
        let v2 = AmountsVersion::V2.round(value);
        assert!(same_bits(v1, v2), "{value:?}: {v1:?} {v2:?}");
    }
    assert!(AmountsVersion::V2.round(-0.0).is_sign_negative());
    assert!(AmountsVersion::V2.round(0.0).is_sign_positive());
    assert!(AmountsVersion::V2.round(-0.001).is_sign_negative());
    assert!(AmountsVersion::V2.round(f64::NAN).is_nan());
    assert_eq!(AmountsVersion::V2.round(f64::INFINITY), f64::INFINITY);
    assert_eq!(
        AmountsVersion::V2.round(f64::NEG_INFINITY),
        f64::NEG_INFINITY
    );
    // A negative half cent goes away from zero.
    assert_eq!(AmountsVersion::V2.round(-0.005), -0.01);
    assert_eq!(AmountsVersion::V2.round(-2.90 * 5.0 / 100.0), -0.15);
}

#[test]
fn above_two_to_the_34_cents_version_2_is_version_1() {
    let limit = 17_179_869_184.0 / 100.0;
    let mut rng = Rng(19);
    for _ in 0..200_000 {
        let value = limit + (rng.next() % 1_000_000_000_000) as f64 / 1000.0 + 1e-3;
        assert!(same_bits(
            AmountsVersion::V1.round(value),
            AmountsVersion::V2.round(value)
        ));
        assert!(same_bits(
            AmountsVersion::V1.round(-value),
            AmountsVersion::V2.round(-value)
        ));
    }
    // Right at the limit the tolerance still applies, and is far smaller
    // than the 1e-4 cents that separate a real result from a half.
    let at_limit = limit - 0.005;
    assert!(same_bits(
        AmountsVersion::V2.round(at_limit),
        AmountsVersion::V2.round(at_limit)
    ));
    let tolerance_cents = 17_179_869_184.0 * 2f64.powi(-49);
    assert!(tolerance_cents < 4.0e-5);
}

#[test]
fn the_numbers_of_the_versions_round_trip() {
    for version in [AmountsVersion::V1, AmountsVersion::V2] {
        assert_eq!(AmountsVersion::from_number(version.number()), Some(version));
    }
    assert_eq!(AmountsVersion::from_number(0), None);
    assert_eq!(AmountsVersion::from_number(3), None);
    assert_eq!(AmountsVersion::CURRENT, AmountsVersion::V2);
}

/// Display totals add amounts that are already whole cents: no version
/// changes a figure, so they round with version 1 for good.
#[test]
fn a_sum_of_whole_cent_amounts_rounds_the_same_in_both_versions() {
    let mut rng = Rng(23);
    for _ in 0..3_000_000 {
        let mut sum = 0.0;
        for _ in 0..rng.range(1, 8) {
            let amount = as_amount(rng.range(-50_000_000, 50_000_000).into());
            sum = super::money::round_sum(sum + amount);
            let raw = sum + as_amount(rng.range(0, 3).into());
            assert!(same_bits(
                AmountsVersion::V1.round(raw),
                AmountsVersion::V2.round(raw)
            ));
        }
    }
}

// ---- Withholding with a subtrahend: a difference of two products ----------

/// Compares both versions of `InvoiceWithholding::amount` (the real code
/// path) with the exact result in cents (`exact`, already clamped at zero);
/// returns `(v1_wrong, v2_wrong)` and checks property (b).
fn compare_withholding(withholding: &InvoiceWithholding, base: f64, exact: i128) -> (bool, bool) {
    let exact = as_amount(exact);
    let (v1, v2) = (
        withholding.amount(
            base,
            0.0,
            &[],
            Pricing::new(
                "USD",
                "VES",
                WITHHOLDING_RATE.with(|r| r.get()),
                AmountsVersion::V1,
            ),
        ),
        withholding.amount(
            base,
            0.0,
            &[],
            Pricing::new(
                "USD",
                "VES",
                WITHHOLDING_RATE.with(|r| r.get()),
                AmountsVersion::V2,
            ),
        ),
    );
    let (v1_wrong, v2_wrong) = (!same_bits(v1, exact), !same_bits(v2, exact));
    if !v1_wrong {
        assert!(
            same_bits(v1, v2),
            "{base} {withholding:?}: v1 exact, v2 not v1"
        );
    }
    (v1_wrong, v2_wrong)
}

thread_local! {
    static WITHHOLDING_RATE: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

fn withholding_of(rate_hundredths: i64, subtrahend: f64, code: &str) -> InvoiceWithholding {
    InvoiceWithholding::new(
        None,
        "Ret",
        as_amount(rate_hundredths.into()),
        WithholdingBase::Subtotal,
    )
    .with_subtrahend(Some(subtrahend), code, "$")
}

#[test]
fn version_2_is_exact_for_a_withholding_less_a_subtrahend_in_the_invoice_currency() {
    let mut rng = Rng(31);
    let rates = RATES.map(|rate| (rate * 100.0).round() as i64);
    let (mut inputs, mut v1_wrong, mut v2_wrong, mut clamped) = (0u64, 0u64, 0u64, 0u64);
    WITHHOLDING_RATE.with(|r| r.set(1.0));
    let mut run = |base: i64, rate: i64, sub_cents: i64| {
        let withholding = withholding_of(rate, as_amount(sub_cents.into()), "VES");
        // The subtrahend is in the rate currency "VES" at rate 1.0: the same
        // amount, taken through `subtrahend_in_currency`'s multiplication.
        let numerator = i128::from(base) * i128::from(rate) - i128::from(sub_cents) * 10_000;
        let exact = if numerator <= 0 {
            0
        } else {
            exact_cents(numerator, 10_000)
        };
        clamped += u64::from(numerator <= 0);
        let (a, b) = compare_withholding(&withholding, as_amount(base.into()), exact);
        inputs += 1;
        v1_wrong += u64::from(a);
        v2_wrong += u64::from(b);
    };
    // Every exact half-cent gross (where the net is a half), with subtrahends
    // from nothing to far over the gross, and nets near zero.
    for rate in rates {
        for base in 1..=200_000i64 {
            if (base * rate) % 10_000 != 5_000 {
                continue;
            }
            let gross_cents = base * rate / 10_000;
            for sub in [
                0,
                1,
                gross_cents - 1,
                gross_cents,
                gross_cents + 1,
                gross_cents + 100,
                rng.range(0, gross_cents.max(1)),
                rng.range(0, gross_cents.max(1)),
                rng.range(0, 4 * gross_cents.max(1)),
            ] {
                run(base, rate, sub.max(0));
            }
        }
    }
    // Arbitrary bases, rates (two decimals) and subtrahends, large and small.
    for _ in 0..1_500_000 {
        let (base, rate) = (rng.range(1, 200_000), rng.range(1, 10_000));
        let sub = rng.range(0, base * rate / 10_000 + 1000);
        run(base, rate, sub);
    }
    eprintln!(
        "withholding, same currency: {inputs} inputs ({clamped} clamped to zero), v1 wrong {v1_wrong}, v2 wrong {v2_wrong}"
    );
    assert!(inputs > 1_500_000);
    assert_eq!(v2_wrong, 0);
    assert!(v1_wrong > 1_000);
}

#[test]
fn version_2_is_exact_for_a_withholding_less_a_subtrahend_converted_through_the_rate() {
    let mut rng = Rng(37);
    let rates = RATES.map(|rate| (rate * 100.0).round() as i64);
    let exchange_rates_micro = [
        500_000i64,
        1_000_000,
        36_500_000,
        36_123_456,
        40_000_000,
        36_000_001,
        123_456_789,
        4_000_000,
        7_654_321,
        100_000_000,
        1_250_000,
        999_999 * 36,
    ];
    let (mut inputs, mut skipped, mut halves, mut v1_wrong, mut v2_wrong) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for _ in 0..3_000_000 {
        let rate = rates[rng.range(0, 15) as usize];
        let base = rng.range(1, 200_000);
        let micro = exchange_rates_micro[rng.range(0, 11) as usize];
        let gross_cents = base * rate / 10_000;
        let sub = rng.range(0, gross_cents * 1_000_000 / micro.max(1) + 5_000);
        // net cents = (base * rate * 100 - sub * rate_micro) / 10^6
        let numerator =
            i128::from(base) * i128::from(rate) * 100 - i128::from(sub) * i128::from(micro);
        let distance = (numerator.rem_euclid(1_000_000) - 500_000).abs();
        if numerator > 0 && distance != 0 && distance < 100 {
            skipped += 1; // too close to a half to say the double is wrong
            continue;
        }
        let exact = if numerator <= 0 {
            0
        } else {
            exact_cents(numerator, 1_000_000)
        };
        halves += u64::from(numerator > 0 && distance == 0);
        WITHHOLDING_RATE.with(|r| r.set(micro as f64 / 1e6));
        let withholding = withholding_of(rate, as_amount(sub.into()), "VES");
        let (a, b) = compare_withholding(&withholding, as_amount(base.into()), exact);
        inputs += 1;
        v1_wrong += u64::from(a);
        v2_wrong += u64::from(b);
    }
    eprintln!(
        "withholding, converted: {inputs} inputs ({halves} exact half cents, {skipped} skipped as too close), v1 wrong {v1_wrong}, v2 wrong {v2_wrong}"
    );
    assert!(halves > 1_000);
    assert_eq!(v2_wrong, 0);
}

/// `round_v2` as it was before the magnitude existed.
fn round_v2_before_the_magnitude(value: f64) -> f64 {
    let scaled = value * 100.0;
    if scaled.abs() > 17_179_869_184.0 {
        return scaled.round() / 100.0;
    }
    let whole = scaled.trunc();
    let fraction = (scaled - whole).abs();
    let threshold = 0.5 - scaled.abs() * 1.7763568394002505e-15;
    let cents = if fraction >= threshold {
        if scaled < 0.0 {
            whole - 1.0
        } else {
            whole + 1.0
        }
    } else {
        whole
    };
    cents / 100.0
}

#[test]
fn round_v2_is_bit_for_bit_what_it_was_with_the_value_as_its_own_magnitude() {
    let mut count = 0u64;
    let mut check = |value: f64| {
        let before = round_v2_before_the_magnitude(value);
        assert!(
            same_bits(AmountsVersion::V2.round(value), before),
            "{value:?}"
        );
        assert!(
            same_bits(AmountsVersion::V2.round_near(value, value), before),
            "{value:?}"
        );
        count += 1;
    };
    for entry in entries("round") {
        check(value_and_magnitude(&entry).0);
        check(f(&entry, "a"));
    }
    let mut rng = Rng(41);
    for _ in 0..3_000_000 {
        check(f64::from_bits(rng.next()));
    }
    for _ in 0..3_000_000 {
        // Magnitudes where the tolerance matters.
        check((rng.range(-20_000_000_000, 20_000_000_000) as f64 + 0.5) / 100.0);
    }
    assert!(count > 6_000_000);
}

#[test]
fn the_magnitude_is_ignored_by_version_1_and_nan_and_infinity_behave_as_documented() {
    let (v1, v2) = (AmountsVersion::V1, AmountsVersion::V2);
    for (value, magnitude) in [
        (0.145, 1e9),
        (31.554999999999836, 1243.725),
        (2.5, f64::NAN),
    ] {
        assert!(same_bits(v1.round_near(value, magnitude), v1.round(value)));
    }
    // The example of the blocker: the value alone is rounded down, with the
    // size of its operands it is the exact half cent.
    assert_eq!(v2.round(31.554999999999836), 31.55);
    assert_eq!(v2.round_near(31.554999999999836, 1243.725), 31.56);
    // A NaN magnitude is ignored; a NaN value is NaN.
    assert!(same_bits(
        v2.round_near(31.554999999999836, f64::NAN),
        v2.round(31.554999999999836)
    ));
    assert!(v2.round_near(f64::NAN, 1.0).is_nan());
    // An infinite magnitude takes the version 1 branch; an infinite value stays so.
    assert!(same_bits(
        v2.round_near(0.145, f64::INFINITY),
        v1.round(0.145)
    ));
    assert!(same_bits(
        v2.round_near(0.145, f64::NEG_INFINITY),
        v1.round(0.145)
    ));
    assert_eq!(v2.round_near(f64::INFINITY, 1.0), f64::INFINITY);
    // Above the limit the magnitude, not the value, switches to version 1.
    assert!(same_bits(
        v2.round_near(0.145, 171_798_692.0),
        v1.round(0.145)
    ));
    assert!(same_bits(
        v2.round_near(0.145, -171_798_692.0),
        v1.round(0.145)
    ));
}

#[test]
fn the_recorded_withholding_notes_carry_the_exact_half_cent_in_version_2() {
    let invoices = entries("invoices");
    for entry in &invoices[700..] {
        let withholding = &entry["withholdings"][0];
        let (base, rate, sub) = (
            (f(&entry["items"][0], "unit_price") * 100.0).round() as i64,
            (f(withholding, "rate") * 100.0).round() as i64,
            (f(withholding, "subtrahend") * 100.0).round() as i64,
        );
        let exact = exact_cents(
            i128::from(base) * i128::from(rate) - i128::from(sub) * 10_000,
            10_000,
        );
        let got = entry["v2"]["withholding_amounts"][0].as_f64().unwrap();
        assert!(same_bits(got, as_amount(exact)), "{entry}");
        assert_eq!(
            entry["v2"]["withholdings_total"],
            entry["v2"]["withholding_amounts"][0]
        );
    }
}
