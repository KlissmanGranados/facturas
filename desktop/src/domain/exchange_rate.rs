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
