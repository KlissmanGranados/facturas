use chrono::{DateTime, Utc};

use super::user::UserSummary;

const PERMISSION_OWNER: &str = "owner";
const PERMISSION_FULL: &str = "full";
const PERMISSION_READ: &str = "read";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Owner,
    /// A grantee that may do everything the owner can do with the account.
    Full,
    Read,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => PERMISSION_OWNER,
            Self::Full => PERMISSION_FULL,
            Self::Read => PERMISSION_READ,
        }
    }

    pub fn can_write(self) -> bool {
        self != Self::Read
    }
}

/// How much a grantee may do on the shared account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantLevel {
    Read,
    Full,
}

impl GrantLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => PERMISSION_READ,
            Self::Full => PERMISSION_FULL,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            PERMISSION_READ => Some(Self::Read),
            PERMISSION_FULL => Some(Self::Full),
            _ => None,
        }
    }

    pub fn permission(self) -> Permission {
        match self {
            Self::Read => Permission::Read,
            Self::Full => Permission::Full,
        }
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
    pub level: GrantLevel,
    pub created_at: DateTime<Utc>,
}
