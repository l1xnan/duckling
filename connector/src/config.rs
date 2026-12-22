use crate::dialect::Connection;
use crate::dialect::cassandra::CassandraConnection;
use crate::dialect::clickhouse::ClickhouseConnection;
use crate::dialect::duckdb::DuckDbConnection;
use crate::dialect::elasticsearch::ElasticsearchConnection;
use crate::dialect::file::FileConnection;
use crate::dialect::folder::FolderConnection;
use crate::dialect::mongodb::MongoConnection;
use crate::dialect::mssql::MssqlConnection;
use crate::dialect::mysql::MySqlConnection;
use crate::dialect::postgres::PostgresConnection;
use crate::dialect::quack::QuackConnection;
use crate::dialect::redis::RedisConnection;
use crate::dialect::sqlite::SqliteConnection;
use crate::ssh_tunnel::DbSshConfig;

/// Fully-resolved connection configuration (secrets already merged).
#[derive(Debug, Clone, Default)]
pub struct ConnectionConfig {
  pub dialect: String,
  pub path: Option<String>,
  pub username: Option<String>,
  pub password: Option<String>,
  pub host: Option<String>,
  pub port: Option<String>,
  pub database: Option<String>,
  pub cwd: Option<String>,
  pub uri: Option<String>,
  pub token: Option<String>,
  pub disable_ssl: Option<bool>,
  /// Quack: glob pattern(s) for file discovery via `SELECT * FROM glob(...)`.
  pub glob: Option<String>,
  /// Postgres: `disable` | `require` (default disable).
  pub ssl_mode: Option<String>,
  pub ssh: Option<DbSshConfig>,
}

impl ConnectionConfig {
  pub fn with_ssh(
    self,
    enabled: Option<bool>,
    host: Option<String>,
    port: Option<String>,
    username: Option<String>,
    password: Option<String>,
    private_key_path: Option<String>,
    passphrase: Option<String>,
  ) -> Self {
    self.with_ssh_ex(
      enabled,
      host,
      port,
      username,
      password,
      private_key_path,
      passphrase,
      None,
    )
  }

  #[allow(clippy::too_many_arguments)]
  pub fn with_ssh_ex(
    mut self,
    enabled: Option<bool>,
    host: Option<String>,
    port: Option<String>,
    username: Option<String>,
    password: Option<String>,
    private_key_path: Option<String>,
    passphrase: Option<String>,
    host_key_policy: Option<String>,
  ) -> Self {
    self.ssh = enabled.filter(|e| *e).map(|_| DbSshConfig {
      enabled: true,
      host: host.unwrap_or_default(),
      port: port.unwrap_or_else(|| "22".to_string()),
      username: username.unwrap_or_default(),
      password,
      private_key_path,
      passphrase,
      host_key_policy,
    });
    self
  }
}

/// Open a dialect connection from a fully-resolved config.
pub fn open(config: ConnectionConfig) -> anyhow::Result<Box<dyn Connection>> {
  match config.dialect.as_str() {
    "folder" => Ok(Box::new(FolderConnection {
      path: config
        .path
        .ok_or_else(|| anyhow::anyhow!("path required for folder"))?,
      cwd: config.cwd,
    })),
    "file" => Ok(Box::new(FileConnection {
      path: config
        .path
        .ok_or_else(|| anyhow::anyhow!("path required for file"))?,
    })),
    "duckdb" => Ok(Box::new(DuckDbConnection {
      path: config
        .path
        .ok_or_else(|| anyhow::anyhow!("path required for duckdb"))?,
      cwd: config.cwd,
    })),
    "sqlite" => Ok(Box::new(SqliteConnection {
      path: config
        .path
        .ok_or_else(|| anyhow::anyhow!("path required for sqlite"))?,
    })),
    "clickhouse" => {
      let mut conn = ClickhouseConnection {
        host: config
          .host
          .ok_or_else(|| anyhow::anyhow!("host required for clickhouse"))?,
        port: config.port.unwrap_or_default(),
        username: config.username.unwrap_or_default(),
        password: config.password.unwrap_or_default(),
        database: config.database,
        ssh: None,
        live: None,
      };
      conn.ssh = config.ssh;
      conn.live = Some(std::sync::Arc::new(std::sync::Mutex::new(None)));
      Ok(Box::new(conn))
    }
    "mysql" | "mariadb" | "tidb" => {
      let dialect_name = match config.dialect.as_str() {
        "mariadb" => "mariadb",
        "tidb" => "tidb",
        _ => "mysql",
      };
      let default_port = crate::dialect::mysql::default_mysql_port(dialect_name).to_string();
      Ok(Box::new(MySqlConnection::with_dialect(
        config
          .host
          .ok_or_else(|| anyhow::anyhow!("host required for {dialect_name}"))?,
        config.port.filter(|p| !p.is_empty()).unwrap_or(default_port),
        config.username.unwrap_or_default(),
        config.password.unwrap_or_default(),
        config.database,
        config.ssh,
        dialect_name,
      )))
    }
    "postgres" | "cockroachdb" => {
      let dialect_name = if config.dialect == "cockroachdb" {
        "cockroachdb"
      } else {
        "postgres"
      };
      let ssl_mode = config
        .ssl_mode
        .as_deref()
        .map(crate::dialect::postgres::SslMode::parse)
        .unwrap_or_default();
      let default_port = if dialect_name == "cockroachdb" {
        "26257"
      } else {
        "5432"
      };
      Ok(Box::new(PostgresConnection::with_dialect(
        config
          .host
          .ok_or_else(|| anyhow::anyhow!("host required for {dialect_name}"))?,
        config
          .port
          .filter(|p| !p.is_empty())
          .unwrap_or_else(|| default_port.to_string()),
        config.username.unwrap_or_default(),
        config.password.unwrap_or_default(),
        config.database,
        config.ssh,
        ssl_mode,
        dialect_name,
      )))
    }
    "mssql" => Ok(Box::new(MssqlConnection::new(
      config
        .host
        .ok_or_else(|| anyhow::anyhow!("host required for mssql"))?,
      config.port.filter(|p| !p.is_empty()).unwrap_or_else(|| "1433".into()),
      config.username.unwrap_or_default(),
      config.password.unwrap_or_default(),
      config.database,
      config.ssh,
    ))),
    "mongodb" => Ok(Box::new(MongoConnection::new(
      config
        .host
        .ok_or_else(|| anyhow::anyhow!("host required for mongodb"))?,
      config
        .port
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "27017".into()),
      config.username.unwrap_or_default(),
      config.password.unwrap_or_default(),
      config.database,
      config.ssh,
    ))),
    "redis" => Ok(Box::new(RedisConnection::new(
      config
        .host
        .ok_or_else(|| anyhow::anyhow!("host required for redis"))?,
      config
        .port
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "6379".into()),
      config.username.unwrap_or_default(),
      config.password.unwrap_or_default(),
      config.database,
      config.ssh,
    ))),
    "cassandra" => Ok(Box::new(CassandraConnection::new(
      config
        .host
        .ok_or_else(|| anyhow::anyhow!("host required for cassandra"))?,
      config
        .port
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "9042".into()),
      config.username.unwrap_or_default(),
      config.password.unwrap_or_default(),
      config.database,
      config.ssh,
    ))),
    "elasticsearch" => Ok(Box::new(ElasticsearchConnection::new(
      config
        .host
        .ok_or_else(|| anyhow::anyhow!("host required for elasticsearch"))?,
      config
        .port
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "9200".into()),
      config.username.unwrap_or_default(),
      config.password.unwrap_or_default(),
      config.database,
      config.ssh,
    ))),
    "quack" => Ok(Box::new(QuackConnection {
      uri: config
        .uri
        .ok_or_else(|| anyhow::anyhow!("uri required for quack"))?,
      token: config.token,
      disable_ssl: config.disable_ssl.unwrap_or(false),
      glob: config.glob,
    })),
    other => Err(anyhow::anyhow!("unsupported dialect: {other}")),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn open_file_and_sqlite() {
    let file = open(ConnectionConfig {
      dialect: "file".into(),
      path: Some("/tmp/a.parquet".into()),
      ..Default::default()
    })
    .unwrap();
    assert_eq!(file.dialect(), "file");
    assert!(file.capabilities().contains(crate::dialect::Caps::QUERY));

    let sqlite = open(ConnectionConfig {
      dialect: "sqlite".into(),
      path: Some("/tmp/a.db".into()),
      ..Default::default()
    })
    .unwrap();
    assert_eq!(sqlite.dialect(), "sqlite");
    assert!(sqlite.capabilities().contains(crate::dialect::Caps::METADATA));
  }

  #[test]
  fn open_capabilities_match_dialect_table() {
    use crate::dialect::{Caps, caps_for_dialect};

    for dialect in [
      "mysql",
      "mariadb",
      "tidb",
      "postgres",
      "cockroachdb",
      "clickhouse",
      "mssql",
      "mongodb",
      "redis",
      "cassandra",
      "elasticsearch",
      "duckdb",
      "sqlite",
      "file",
      "folder",
      "quack",
    ] {
      let mut cfg = ConnectionConfig {
        dialect: dialect.into(),
        host: Some("127.0.0.1".into()),
        port: Some("1".into()),
        path: Some("/tmp/x".into()),
        uri: Some("quack:x".into()),
        username: Some("u".into()),
        password: Some("p".into()),
        ..Default::default()
      };
      if dialect == "duckdb" {
        cfg.path = Some(":memory:".into());
      }
      let conn = open(cfg).unwrap();
      assert_eq!(
        conn.capabilities().bits(),
        caps_for_dialect(dialect).bits(),
        "caps mismatch for {dialect}"
      );
      // sanity: every openable dialect can query
      assert!(conn.capabilities().contains(Caps::QUERY));
    }
  }

  #[test]
  fn open_rejects_unknown() {
    let result = open(ConnectionConfig {
      dialect: "not-a-db".into(),
      ..Default::default()
    });
    assert!(result.is_err());
    assert!(
      result
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default()
        .contains("unsupported dialect")
    );
  }

  #[test]
  fn open_network_dialects() {
    for dialect in [
      "mysql",
      "mariadb",
      "tidb",
      "postgres",
      "cockroachdb",
      "clickhouse",
      "mssql",
      "mongodb",
      "redis",
      "cassandra",
      "elasticsearch",
    ] {
      let cfg = ConnectionConfig {
        dialect: dialect.into(),
        host: Some("127.0.0.1".into()),
        port: Some("3306".into()),
        username: Some("u".into()),
        password: Some("p".into()),
        database: Some("d".into()),
        ..Default::default()
      };
      assert!(open(cfg).is_ok(), "failed for {dialect}");
    }
  }

  #[test]
  fn with_ssh_builds_config() {
    let cfg = ConnectionConfig {
      dialect: "mysql".into(),
      host: Some("db".into()),
      port: Some("3306".into()),
      ..Default::default()
    }
    .with_ssh(
      Some(true),
      Some("bastion".into()),
      None,
      Some("deploy".into()),
      Some("pw".into()),
      None,
      None,
    );
    let ssh = cfg.ssh.unwrap();
    assert!(ssh.enabled);
    assert_eq!(ssh.host, "bastion");
    assert_eq!(ssh.port, "22");
    assert_eq!(ssh.username, "deploy");
  }
}
