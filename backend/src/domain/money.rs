pub const CENTS_PER_UNIT: f64 = 100.0;

/// Largest magnitude, in cents, at which version 2 applies its tolerance
/// (2^34 cents, 171,798,691.84 units). Above it version 2 is version 1.
const V2_LIMIT_CENTS: f64 = 17_179_869_184.0;
/// Version 2's relative tolerance: 2^-49, which is 3.2 times the largest
/// relative error the product or quotient of two-decimal amounts, rates and
/// quantities can carry in a double (five operations at 2^-53 each).
const V2_TOLERANCE: f64 = 1.7763568394002505e-15;

/// Which rounding rule computed the amounts of an invoice (its
/// `amounts_version`). An invoice keeps the rule it was created or last
/// edited with, so what an issued invoice shows never changes when the rule
/// of the newer ones does. Every amount of an invoice is computed through its
/// version; there is no rounding function that does not take one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AmountsVersion {
    /// The original rule, kept bit for bit: `(value * 100).round() / 100` on
    /// the binary double, which rounds some exact half cents down
    /// (`2.90 * 5 / 100` gives 0.14).
    V1,
    /// The corrected rule: an exact decimal half cent rounds away from zero
    /// (`2.90 * 5 / 100` gives 0.15). See `round_v2`.
    V2,
}

impl AmountsVersion {
    /// The version of every invoice created or edited now.
    pub const CURRENT: Self = Self::V2;

    pub fn number(self) -> i16 {
        match self {
            Self::V1 => 1,
            Self::V2 => 2,
        }
    }

    pub fn from_number(number: i16) -> Option<Self> {
        match number {
            1 => Some(Self::V1),
            2 => Some(Self::V2),
            _ => None,
        }
    }

    /// Rounds a `value` that came out of operations on larger operands (a
    /// difference of two products) whose size is `magnitude`. Version 1
    /// ignores the magnitude; version 2 is `round_v2_near`.
    pub fn round_near(self, value: f64, magnitude: f64) -> f64 {
        match self {
            Self::V1 => round_v1(value),
            Self::V2 => round_v2_near(value, magnitude),
        }
    }

    /// Rounds `value` to cents with this version's rule.
    pub fn round(self, value: f64) -> f64 {
        match self {
            Self::V1 => round_v1(value),
            Self::V2 => round_v2(value),
        }
    }
}

/// Rounds a sum of amounts that are already whole cents (the display totals
/// across invoices). Such a sum is a whole number of cents up to the error of
/// the additions, nowhere near a half cent, so version 1 and version 2 give
/// the same figure for every sum (pinned by a test); it uses version 1, which
/// can never change.
pub fn round_sum(value: f64) -> f64 {
    AmountsVersion::V1.round(value)
}

/// Version 1. Do not edit: issued invoices depend on every bit of it.
fn round_v1(value: f64) -> f64 {
    (value * CENTS_PER_UNIT).round() / CENTS_PER_UNIT
}

/// Version 2: version 1 with the half-cent threshold lowered by a tolerance
/// that covers the error of the double operations that produced the value.
/// `round_v2(value)` is `round_v2_near(value, value)`.
///
/// `round_v2_near(value, magnitude)` is a fixed sequence of IEEE-754 binary64
/// operations (round to nearest, ties to even) and integer-valued doubles,
/// reproducible bit for bit by any language with binary64 `*`, `/`, `+`, `-`,
/// `trunc`, `abs` and comparisons (no library, no string, no `max`):
///
/// 1. `scaled = value * 100`.
/// 2. `reach = |scaled|`; `other = |magnitude * 100|`; `if other > reach {
///    reach = other }` (a plain comparison, never a max function: it is false
///    when either side is NaN).
/// 3. If `reach > 2^34` (17179869184): return `round(scaled) / 100`, where
///    `round` is half away from zero (version 1's expression, which also
///    returns an infinity as it is). Otherwise continue.
/// 4. `whole = trunc(scaled)` (toward zero; keeps the sign of a zero).
/// 5. `fraction = |scaled - whole|` (exact).
/// 6. `threshold = 0.5 - reach * 1.7763568394002505e-15` (that constant is
///    2^-49).
/// 7. If `fraction >= threshold` (false when `scaled` is NaN) the magnitude
///    goes up: `cents = whole + 1` when `scaled` is positive and `whole - 1`
///    when it is negative. Otherwise `cents = whole`.
/// 8. Return `cents / 100`.
///
/// `magnitude` is the size of the operands that produced `value` when the
/// error of the double operations comes from them and not from the (smaller)
/// value: a difference of two large products. A NaN `value` gives NaN. A NaN
/// `magnitude` is ignored (step 2 keeps `|scaled|`). An infinite `value` or
/// `magnitude` takes step 3 (version 1's result: an infinite value stays
/// infinite, a finite one is rounded as version 1). Zeros, infinities and NaN
/// come back as version 1 returns them (`-0.0` stays `-0.0`). Only a fraction
/// in `[0.5 - tolerance, 0.5)` differs from version 1, which rounds it down.
///
/// Exact (equal to the decimal rounding half away from zero) for `reach <=
/// 171,798,691.84` when the exact decimal product or quotient is at least
/// 1e-4 cents away from a half unless it is exactly one: amounts of two
/// decimals times a rate of up to two decimals, quantities of up to three
/// decimals times a price of two decimals (both exact over the whole range,
/// checked on the inputs closest to a half cent), and amounts of two decimals
/// over an exchange rate of up to six decimals as long as the amount does not
/// exceed 1,000,000 units (1e8 cents; checked on the closest inputs, which
/// first fail at about 2e8 cents). Outside those inputs the rule is still
/// deterministic, but a result that is a hair under a half cent (within the
/// tolerance, 1.8e-15 relative to `reach`) is taken for a half. Above the
/// range it is version 1.
fn round_v2_near(value: f64, magnitude: f64) -> f64 {
    let scaled = value * CENTS_PER_UNIT;
    let mut reach = scaled.abs();
    let other = (magnitude * CENTS_PER_UNIT).abs();
    if other > reach {
        reach = other;
    }
    if reach > V2_LIMIT_CENTS {
        return scaled.round() / CENTS_PER_UNIT;
    }
    let whole = scaled.trunc();
    let fraction = (scaled - whole).abs();
    let threshold = 0.5 - reach * V2_TOLERANCE;
    let cents = if fraction >= threshold {
        if scaled < 0.0 {
            whole - 1.0
        } else {
            whole + 1.0
        }
    } else {
        whole
    };
    cents / CENTS_PER_UNIT
}

fn round_v2(value: f64) -> f64 {
    round_v2_near(value, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_cents() {
        let round_money = round_v1;
        assert_eq!(round_money(3.333), 3.33);
        assert_eq!(round_money(1.005 * 100.0), 100.5);
        assert_eq!(round_money(0.335 * 10.0), 3.35);
    }
}
