//! Invoice PDF rendering with a dependency-free PDF writer.

pub mod document;
pub mod fonts;
pub mod invoice;
pub mod labels;

pub const CONTENT_TYPE: &str = "application/pdf";
