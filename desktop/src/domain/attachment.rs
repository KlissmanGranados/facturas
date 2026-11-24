#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    pub id: i64,
    pub invoice_id: i64,
    pub file_name: String,
    pub content_type: String,
    pub size_bytes: i64,
    pub created_at: String,
}
