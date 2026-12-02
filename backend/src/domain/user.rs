use chrono::{DateTime, Utc};

use super::error::{DomainResult, ErrorCode};

pub const USERNAME_MIN_LEN: usize = 3;
pub const USERNAME_MAX_LEN: usize = 32;
pub const PASSWORD_MIN_LEN: usize = 8;
const USERNAME_SYMBOLS: [char; 3] = ['.', '_', '-'];
const ROLE_ADMIN: &str = "admin";
const ROLE_USER: &str = "user";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => ROLE_ADMIN,
            Self::User => ROLE_USER,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            ROLE_ADMIN => Some(Self::Admin),
            ROLE_USER => Some(Self::User),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub created_at: DateTime<Utc>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub mfa_enabled: bool,
    pub has_passkeys: bool,
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }

    pub fn summary(&self) -> UserSummary {
        UserSummary {
            id: self.id,
            username: self.username.clone(),
            display_name: self.display_name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UserSummary {
    pub id: i64,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct UserInput {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewUser {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub role: Role,
}

pub fn normalize_username(raw: &str) -> String {
    raw.trim().to_lowercase()
}

pub fn is_valid_username(username: &str) -> bool {
    let length = username.chars().count();
    (USERNAME_MIN_LEN..=USERNAME_MAX_LEN).contains(&length)
        && username
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || USERNAME_SYMBOLS.contains(&c))
}

impl UserInput {
    pub fn prepare(&self) -> DomainResult<NewUser> {
        let username = normalize_username(&self.username);
        if !is_valid_username(&username) {
            return Err(ErrorCode::UserUsernameInvalid.into());
        }
        let display_name = self.display_name.trim().to_string();
        if display_name.is_empty() {
            return Err(ErrorCode::UserDisplayNameRequired.into());
        }
        if self.password.chars().count() < PASSWORD_MIN_LEN {
            return Err(ErrorCode::UserPasswordTooShort.into());
        }
        let role = Role::parse(self.role.trim()).ok_or(ErrorCode::UserRoleInvalid)?;
        Ok(NewUser {
            username,
            display_name,
            password: self.password.clone(),
            role,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> UserInput {
        UserInput {
            username: "  Ana.Perez_1 ".into(),
            display_name: " Ana ".into(),
            password: "12345678".into(),
            role: "user".into(),
        }
    }

    #[test]
    fn prepare_normalizes_username_and_display_name() {
        let user = input().prepare().unwrap();
        assert_eq!(user.username, "ana.perez_1");
        assert_eq!(user.display_name, "Ana");
        assert_eq!(user.role, Role::User);
    }

    #[test]
    fn username_rules() {
        assert!(is_valid_username("abc"));
        assert!(is_valid_username("a-b.c_d"));
        assert!(!is_valid_username("ab"));
        assert!(!is_valid_username(&"a".repeat(33)));
        assert!(is_valid_username(&"a".repeat(32)));
        assert!(!is_valid_username("ana perez"));
        assert!(!is_valid_username("añana"));
    }

    #[test]
    fn prepare_rejects_invalid_values() {
        let code = |input: UserInput| input.prepare().unwrap_err().code;
        assert_eq!(
            code(UserInput {
                username: "x".into(),
                ..input()
            }),
            ErrorCode::UserUsernameInvalid
        );
        assert_eq!(
            code(UserInput {
                display_name: "  ".into(),
                ..input()
            }),
            ErrorCode::UserDisplayNameRequired
        );
        assert_eq!(
            code(UserInput {
                password: "1234567".into(),
                ..input()
            }),
            ErrorCode::UserPasswordTooShort
        );
        assert_eq!(
            code(UserInput {
                role: "root".into(),
                ..input()
            }),
            ErrorCode::UserRoleInvalid
        );
        assert_eq!(
            UserInput {
                role: "admin".into(),
                ..input()
            }
            .prepare()
            .unwrap()
            .role,
            Role::Admin
        );
    }
}
