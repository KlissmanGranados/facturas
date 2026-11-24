use chrono::{DateTime, Utc};

use super::user::UserSummary;

const PERMISSION_OWNER: &str = "owner";
const PERMISSION_READ: &str = "read";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Owner,
    Read,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => PERMISSION_OWNER,
            Self::Read => PERMISSION_READ,
        }
    }

    pub fn can_write(self) -> bool {
        self == Self::Owner
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccountAccess {
    pub owner: UserSummary,
    pub permission: Permission,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grant {
    pub reader: UserSummary,
    pub created_at: DateTime<Utc>,
}
