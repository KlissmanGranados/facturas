pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_USER: &str = "user";
pub const PERMISSION_OWNER: &str = "owner";
pub const PERMISSION_READ: &str = "read";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Admin,
    User,
}

impl Role {
    pub const ALL: [Role; 2] = [Role::User, Role::Admin];

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Admin => ROLE_ADMIN,
            Role::User => ROLE_USER,
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == ROLE_ADMIN {
            Role::Admin
        } else {
            Role::User
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Owner,
    Read,
}

impl Permission {
    pub fn parse(value: &str) -> Self {
        match value {
            PERMISSION_OWNER => Permission::Owner,
            PERMISSION_READ => Permission::Read,
            _ => Permission::Read,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub created_at: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub mfa_enabled: bool,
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

#[derive(Debug, Clone, PartialEq)]
pub struct NewUser {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub role: Role,
}

impl Default for NewUser {
    fn default() -> Self {
        Self {
            username: String::new(),
            display_name: String::new(),
            password: String::new(),
            role: Role::User,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccountAccess {
    pub owner: UserSummary,
    pub permission: Permission,
}

impl AccountAccess {
    pub fn id(&self) -> i64 {
        self.owner.id
    }

    pub fn is_writable(&self) -> bool {
        self.permission == Permission::Owner
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Grant {
    pub reader: UserSummary,
    pub created_at: String,
}
