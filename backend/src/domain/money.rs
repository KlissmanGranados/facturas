pub const CENTS_PER_UNIT: f64 = 100.0;

pub fn round_money(value: f64) -> f64 {
    (value * CENTS_PER_UNIT).round() / CENTS_PER_UNIT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_cents() {
        assert_eq!(round_money(3.333), 3.33);
        assert_eq!(round_money(1.005 * 100.0), 100.5);
        assert_eq!(round_money(0.335 * 10.0), 3.35);
    }
}
