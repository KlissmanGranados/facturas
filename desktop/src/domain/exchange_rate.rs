/// An exchange rate suggested by the server from a public source. It is
/// reference-only: the user may keep, edit or replace it.
#[derive(Debug, Clone, PartialEq)]
pub struct RateSuggestion {
    /// Units of the invoice currency per 1 unit of the rate currency.
    pub rate: f64,
    pub source: String,
    pub source_url: String,
    /// RFC 3339 instant the source value was fetched.
    pub fetched_at: String,
    /// Server-computed age of the rate when it was sent; absent on older
    /// backends.
    pub age_seconds: Option<u64>,
    /// The rate is older than the server's freshness window.
    pub stale: bool,
}

/// What the editor does with the rate when the invoice currency changes.
#[derive(Debug, Clone, PartialEq)]
pub enum RateFill {
    /// Same currency as the rate reference: the rate is 1.
    Same,
    Suggested(RateSuggestion),
    /// No suggestion available: the rate is left empty for manual entry.
    Manual,
}

/// How long ago a suggested rate was updated, bucketed for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateAge {
    JustNow,
    Minutes(u64),
    Hours(u64),
    Days(u64),
}

const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 3_600;
const SECONDS_PER_DAY: u64 = 86_400;

impl RateAge {
    /// Buckets an age in seconds: under a minute is "just now", then
    /// minutes, hours (from 60 min) and days (from 24 h), truncated.
    pub fn from_seconds(seconds: u64) -> Self {
        match seconds {
            s if s < SECONDS_PER_MINUTE => Self::JustNow,
            s if s < SECONDS_PER_HOUR => Self::Minutes(s / SECONDS_PER_MINUTE),
            s if s < SECONDS_PER_DAY => Self::Hours(s / SECONDS_PER_HOUR),
            s => Self::Days(s / SECONDS_PER_DAY),
        }
    }
}

impl RateSuggestion {
    /// Age of the rate: the server-computed age plus the time elapsed since
    /// the response was received. `None` for an older backend without it.
    pub fn age_seconds_at(&self, elapsed_since_receipt: u64) -> Option<u64> {
        self.age_seconds
            .map(|age| age.saturating_add(elapsed_since_receipt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn age_is_bucketed_at_the_thresholds() {
        let cases = [
            (0, RateAge::JustNow),
            (59, RateAge::JustNow),
            (60, RateAge::Minutes(1)),
            (240, RateAge::Minutes(4)),
            (3_599, RateAge::Minutes(59)),
            (3_600, RateAge::Hours(1)),
            (7_200, RateAge::Hours(2)),
            (86_399, RateAge::Hours(23)),
            (86_400, RateAge::Days(1)),
            (259_200, RateAge::Days(3)),
        ];
        for (seconds, expected) in cases {
            assert_eq!(RateAge::from_seconds(seconds), expected, "{seconds} s");
        }
    }

    fn quote(age_seconds: Option<u64>) -> RateSuggestion {
        RateSuggestion {
            rate: 36.5,
            source: "BCV".into(),
            source_url: "u".into(),
            fetched_at: "t".into(),
            age_seconds,
            stale: false,
        }
    }

    #[test]
    fn age_adds_the_time_elapsed_since_receipt() {
        assert_eq!(quote(Some(200)).age_seconds_at(40), Some(240));
        assert_eq!(quote(None).age_seconds_at(40), None);
        assert_eq!(quote(Some(u64::MAX)).age_seconds_at(5), Some(u64::MAX));
    }
}
