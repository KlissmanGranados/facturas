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
    /// A normal user that was also given administration rights.
    pub admin_granted: bool,
    /// Set while the account is deactivated.
    pub disabled_at: Option<DateTime<Utc>>,
    pub must_change_password: bool,
    pub created_at: DateTime<Utc>,
    pub email: Option<String>,
    pub email_verified: bool,
    pub mfa_enabled: bool,
    pub has_passkeys: bool,
}

impl User {
    /// A pure admin: manages the system and owns no business data.
    pub fn is_admin(&self) -> bool {
        self.role == Role::Admin
    }

    /// May use the system administration endpoints: a pure admin or a user
    /// that was granted administration rights.
    pub fn can_admin(&self) -> bool {
        self.is_admin() || self.admin_granted
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled_at.is_some()
    }

    /// The single authorization rule behind every administration operation.
    pub fn require_admin(&self) -> DomainResult<()> {
        if self.is_disabled() {
            Err(ErrorCode::AuthAccountDisabled.into())
        } else if self.can_admin() {
            Ok(())
        } else {
            Err(ErrorCode::AccessAdminRequired.into())
        }
    }

    /// Counts as an administrator right now: not deactivated and a pure
    /// admin or granted administration rights.
    pub fn is_active_admin(&self) -> bool {
        self.can_admin() && !self.is_disabled()
    }

    pub fn summary(&self) -> UserSummary {
        UserSummary {
            id: self.id,
            username: self.username.clone(),
            display_name: self.display_name.clone(),
        }
    }
}

/// What an administrator may change on another account.
#[derive(Debug, Clone, PartialEq)]
pub enum AdminChange {
    SetDisabled(bool),
    SetAdminGranted(bool),
    /// Stores the new password hash and forces a change at the next sign-in.
    ResetPassword {
        password_hash: String,
    },
}

impl AdminChange {
    /// Sessions end whenever the account is deactivated or its password reset.
    pub fn revokes_sessions(&self) -> bool {
        matches!(self, Self::SetDisabled(true) | Self::ResetPassword { .. })
    }

    /// The rules every administrator change obeys. `other_active_admins`
    /// counts the active administrators besides `target`; callers evaluate
    /// it under the same lock that applies the change.
    pub fn check(
        &self,
        actor_id: i64,
        target: &User,
        other_active_admins: i64,
    ) -> DomainResult<()> {
        let own_account = actor_id == target.id;
        let removes_admin = matches!(self, Self::SetDisabled(true) | Self::SetAdminGranted(false));
        match self {
            Self::SetAdminGranted(_) if target.is_admin() => {
                return Err(ErrorCode::UserAdminRoleFixed.into());
            }
            Self::SetDisabled(true) | Self::SetAdminGranted(false) | Self::ResetPassword { .. }
                if own_account =>
            {
                return Err(ErrorCode::UserSelfActionForbidden.into());
            }
            _ => {}
        }
        if removes_admin && target.is_active_admin() && other_active_admins == 0 {
            return Err(ErrorCode::UserLastAdmin.into());
        }
        Ok(())
    }
}

pub fn validate_password(password: &str) -> DomainResult<()> {
    if password.chars().count() < PASSWORD_MIN_LEN {
        Err(ErrorCode::UserPasswordTooShort.into())
    } else {
        Ok(())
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
        validate_password(&self.password)?;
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
