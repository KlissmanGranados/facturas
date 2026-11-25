//! The `DATABASE_URL` as `libpq` environment variables for `pg_dump`, so
//! the password never appears on a command line.

/// What `pg_dump` needs to reach the database.
#[derive(Clone, PartialEq, Eq)]
pub struct DumpConnection {
    pub host: Option<String>,
    pub port: Option<String>,
    pub user: Option<String>,
    pub password: Option<String>,
    pub database: Option<String>,
    pub sslmode: Option<String>,
}

impl std::fmt::Debug for DumpConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DumpConnection")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("database", &self.database)
            .field("sslmode", &self.sslmode)
            .finish()
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("DATABASE_URL is not a postgres:// or postgresql:// URL")]
pub struct InvalidDatabaseUrl;

impl DumpConnection {
    /// Parses `postgres://user:password@host:port/database?sslmode=...`
    /// (also `postgresql://`). Parts may be percent-encoded.
    pub fn parse(url: &str) -> Result<Self, InvalidDatabaseUrl> {
        let rest = url
            .strip_prefix("postgres://")
            .or_else(|| url.strip_prefix("postgresql://"))
            .ok_or(InvalidDatabaseUrl)?;
        let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (authority, database) = rest.split_once('/').unwrap_or((rest, ""));
        let (credentials, host_port) = match authority.rsplit_once('@') {
            Some((credentials, host_port)) => (Some(credentials), host_port),
            None => (None, authority),
        };
        let (user, password) = match credentials {
            Some(credentials) => match credentials.split_once(':') {
                Some((user, password)) => (non_empty(decode(user)), non_empty(decode(password))),
                None => (non_empty(decode(credentials)), None),
            },
            None => (None, None),
        };
        let (host, port) = split_host_port(host_port);
        let mut sslmode = None;
        let mut host_override = None;
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "sslmode" => sslmode = non_empty(decode(value)),
                // `?host=/var/run/postgresql` selects a socket directory.
                "host" => host_override = non_empty(decode(value)),
                _ => {}
            }
        }
        Ok(Self {
            host: host_override.or_else(|| non_empty(decode(&host))),
            port: non_empty(port),
            user,
            password,
            database: non_empty(decode(database)),
            sslmode,
        })
    }

    /// The `PG*` variables to set on the child process.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        [
            ("PGHOST", &self.host),
            ("PGPORT", &self.port),
            ("PGUSER", &self.user),
            ("PGPASSWORD", &self.password),
            ("PGDATABASE", &self.database),
            ("PGSSLMODE", &self.sslmode),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.clone().map(|value| (name, value)))
        .collect()
    }
}

fn split_host_port(host_port: &str) -> (String, String) {
    // IPv6 literals are bracketed: [::1]:5432
    if let Some((host, rest)) = host_port
        .strip_prefix('[')
        .and_then(|stripped| stripped.split_once(']'))
    {
        return (host.to_string(), rest.trim_start_matches(':').to_string());
    }
    match host_port.rsplit_once(':') {
        Some((host, port)) => (host.to_string(), port.to_string()),
        None => (host_port.to_string(), String::new()),
    }
}

fn non_empty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_url_becomes_libpq_variables() {
        let connection = DumpConnection::parse(
            "postgres://app:p%40ss%3Aw%2Fd@db.internal:6543/facturas?sslmode=require",
        )
        .unwrap();
        assert_eq!(
            connection.env(),
            vec![
                ("PGHOST", "db.internal".to_string()),
                ("PGPORT", "6543".to_string()),
                ("PGUSER", "app".to_string()),
                ("PGPASSWORD", "p@ss:w/d".to_string()),
                ("PGDATABASE", "facturas".to_string()),
                ("PGSSLMODE", "require".to_string()),
            ]
        );
    }

    #[test]
    fn missing_parts_are_left_to_libpq_defaults() {
        let connection = DumpConnection::parse("postgresql://localhost/facturas").unwrap();
        assert_eq!(
            connection.env(),
            vec![
                ("PGHOST", "localhost".to_string()),
                ("PGDATABASE", "facturas".to_string())
            ]
        );
        let ipv6 = DumpConnection::parse("postgres://u@[::1]:5432/d").unwrap();
        assert_eq!(ipv6.host.as_deref(), Some("::1"));
        assert_eq!(ipv6.port.as_deref(), Some("5432"));
    }

    #[test]
    fn only_postgres_urls_are_accepted_and_the_password_is_never_printed() {
        assert_eq!(
            DumpConnection::parse("mysql://x/y"),
            Err(InvalidDatabaseUrl)
        );
        let connection = DumpConnection::parse("postgres://u:topsecret@h/d").unwrap();
        assert!(!format!("{connection:?}").contains("topsecret"));
    }
}
