pub const DOCUMENT_TYPE_RIF: &str = "RIF";
pub const DOCUMENT_TYPE_ID_CARD: &str = "Cédula";
pub const DOCUMENT_TYPE_NIT: &str = "NIT";
pub const DOCUMENT_TYPE_PASSPORT: &str = "Pasaporte";

pub const DOCUMENT_TYPES: [&str; 4] = [
    DOCUMENT_TYPE_RIF,
    DOCUMENT_TYPE_ID_CARD,
    DOCUMENT_TYPE_NIT,
    DOCUMENT_TYPE_PASSPORT,
];

#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub id: Option<i64>,
    pub name: String,
    pub document_type: String,
    pub document_number: String,
    pub email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
}

impl Client {
    pub fn new() -> Self {
        Self {
            id: None,
            name: String::new(),
            document_type: DOCUMENT_TYPE_RIF.to_string(),
            document_number: String::new(),
            email: String::new(),
            phone: String::new(),
            address: String::new(),
            city: String::new(),
        }
    }
}
