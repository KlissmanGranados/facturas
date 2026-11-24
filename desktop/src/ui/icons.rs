pub const ADD: &str = "➕";
pub const ATTACH: &str = "📎";
pub const BRAND: &str = "F";
pub const CALENDAR: &str = "📅";
pub const CHART: &str = "📊";
pub const CLOSE: &str = "🗙";
pub const DELETE: &str = "🗑";
pub const DIRTY_MARK: &str = "•";
pub const DOCUMENT: &str = "📄";
pub const DOWNLOAD: &str = "⬇";
pub const EDIT: &str = "✏";
pub const EMPTY_CELL: &str = "—";
pub const ERROR: &str = "⚠";
pub const INFO: &str = "ℹ";
pub const LOGOUT: &str = "⎋";
pub const MONEY: &str = "💰";
pub const MORE: &str = "…";
pub const MOON: &str = "🌙";
pub const NEXT: &str = "▶";
pub const NO_RESULTS: &str = "🔎";
pub const OK: &str = "✔";
pub const PAUSE: &str = "⏸";
pub const PERCENT: &str = "%";
pub const PEOPLE: &str = "👥";
pub const PREVIOUS: &str = "◀";
pub const READ_ONLY: &str = "🔒";
pub const REQUIRED: &str = "*";
pub const RESET: &str = "↺";
pub const SAVE: &str = "💾";
pub const SEARCH: &str = "🔍";
pub const SHARE: &str = "🤝";
pub const SUN: &str = "☀";
pub const USER: &str = "👤";

pub fn with_icon(icon: &str, text: &str) -> String {
    format!("{icon}  {text}")
}
