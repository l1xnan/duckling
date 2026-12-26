use std::env;

use clap::Args;
use connector::ConnectionConfig;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::app_connections::{find_app_connection, list_app_connections};
use crate::profiles::{default_config_path, interpolate_flags, load_store};

#[derive(Debug, Clone, Default, Args, Serialize, Deserialize)]
pub struct ConnFlags {
  /// Named CLI profile, or a saved desktop connection id / display name.
  #[arg(long, global = true, env = "DUCKLING_CONNECTION")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub connection: Option<String>,

  /// Connection URL (`sqlite://`, `duckdb://`, `mysql://`, `postgres://`, ...).
  #[arg(long, global = true, env = "DUCKLING_URL")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub url: Option<String>,

  /// Dialect: duckdb, sqlite, mysql, mariadb, tidb, postgres, cockroachdb, clickhouse, file, folder, quack.
  #[arg(long, global = true, env = "DUCKLING_DIALECT")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub dialect: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_PATH")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub path: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_HOST")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub host: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_PORT")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub port: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_DATABASE")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub database: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_USERNAME")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub username: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_PASSWORD")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub password: Option<String>,

  /// Read the password from this environment variable.
  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub password_env: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_URI")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub uri: Option<String>,

  #[arg(long, global = true, env = "DUCKLING_TOKEN")]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub token: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cwd: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub glob: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub disable_ssl: Option<bool>,

  /// Postgres TLS: disable | require
  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssl_mode: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_host: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_port: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_username: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_password: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_private_key_path: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_passphrase: Option<String>,

  #[arg(long, global = true)]
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh_host_key_policy: Option<String>,

  /// CLI connections JSON path.
  #[arg(long, global = true, env = "DUCKLING_CLI_CONFIG")]
  #[serde(skip)]
  pub config: Option<String>,

  /// Desktop app data directory. Overrides auto-detection.
  #[arg(long, global = true, env = "DUCKLING_APP_DATA")]
  #[serde(skip)]
  pub app_data: Option<String>,

  /// Desktop app identifier (`com.duckling.dev` or `com.duckling.gpui`).
  #[arg(long, global = true, env = "DUCKLING_APP_ID")]
  #[serde(skip)]
  pub app_id: Option<String>,
}

impl ConnFlags {
  pub fn merge_from(&mut self, other: &ConnFlags) {
    macro_rules! take {
      ($field:ident) => {
        if self.$field.is_none() {
          self.$field = other.$field.clone();
        }
      };
    }
    take!(connection);
    take!(url);
    take!(dialect);
    take!(path);
    take!(host);
    take!(port);
    take!(database);
    take!(username);
    take!(password);
    take!(password_env);
    take!(uri);
    take!(token);
    take!(cwd);
    take!(glob);
    take!(disable_ssl);
    take!(ssl_mode);
    take!(ssh_host);
    take!(ssh_port);
    take!(ssh_username);
    take!(ssh_password);
    take!(ssh_private_key_path);
    take!(ssh_passphrase);
    take!(ssh_host_key_policy);
    take!(config);
  }

  pub fn from_json(value: &serde_json::Value) -> Self {
    serde_json::from_value(value.clone()).unwrap_or_default()
  }
}

pub fn resolve_flags(flags: &ConnFlags) -> anyhow::Result<ConnFlags> {
  let mut resolved = flags.clone();
  let config_path = flags
    .config
    .as_ref()
    .map(std::path::PathBuf::from)
    .unwrap_or_else(default_config_path);
  let store = load_store(&config_path)?;

  let explicit_name = resolved
    .connection
    .clone()
    .or_else(|| env::var("DUCKLING_CONNECTION").ok())
    .filter(|s| !s.trim().is_empty());
  let profile_name = explicit_name.clone().or(store.default.clone());

  if let Some(name) = profile_name.filter(|s| !s.trim().is_empty()) {
    if let Some(profile) = store.connections.get(&name) {
      resolved.merge_from(&interpolate_flags(&profile.conn));
      resolved.connection = Some(name);
    } else if let Some(saved) = find_app_connection(&name)? {
      resolved.merge_from(&saved.flags);
      resolved.connection = Some(saved.name);
    } else if explicit_name.is_some() {
      anyhow::bail!(
        "unknown connection '{name}'. Available: {}",
        available_connection_names(&store)
      );
    }
  } else if resolved.dialect.is_none() && resolved.url.is_none() && resolved.path.is_none() {
    let names = saved_connection_names(&store);
    if names.len() == 1 {
      let name = names[0].clone();
      if let Some(profile) = store.connections.get(&name) {
        resolved.merge_from(&interpolate_flags(&profile.conn));
        resolved.connection = Some(name);
      } else if let Some(saved) = find_app_connection(&name)? {
        resolved.merge_from(&saved.flags);
        resolved.connection = Some(saved.name);
      }
    }
  }

  resolved = interpolate_flags(&resolved);

  if resolved.password.is_none()
    && let Some(var) = resolved.password_env.clone()
  {
    resolved.password = env::var(var).ok();
  }

  if let Some(url) = resolved.url.clone() {
    apply_url(&mut resolved, &url)?;
  }

  if resolved.dialect.is_none()
    && let Some(path) = resolved.path.clone()
  {
    resolved.dialect = infer_dialect_from_path(&path);
  }

  Ok(resolved)
}

fn infer_dialect_from_path(path: &str) -> Option<String> {
  let lower = path.to_ascii_lowercase();
  if lower.ends_with(".duckdb") || lower.ends_with(".ddb") {
    Some("duckdb".into())
  } else if lower.ends_with(".db") || lower.ends_with(".sqlite") || lower.ends_with(".sqlite3") {
    Some("sqlite".into())
  } else if lower.ends_with(".parquet")
    || lower.ends_with(".csv")
    || lower.ends_with(".json")
    || lower.ends_with(".tsv")
    || lower.ends_with(".xlsx")
  {
    Some("file".into())
  } else if std::path::Path::new(path).is_dir() {
    Some("folder".into())
  } else {
    None
  }
}

pub fn saved_connection_names(store: &crate::profiles::ProfileStore) -> Vec<String> {
  let mut names: Vec<String> = store.connections.keys().cloned().collect();
  if let Ok(saved) = list_app_connections() {
    for item in saved {
      if !names.iter().any(|n| n == &item.name || n == &item.id) {
        names.push(item.name);
      }
    }
  }
  names
}

pub fn available_connection_names(store: &crate::profiles::ProfileStore) -> String {
  let names = saved_connection_names(store);
  if names.is_empty() {
    "(none)".into()
  } else {
    names.join(", ")
  }
}

pub fn apply_url(flags: &mut ConnFlags, raw: &str) -> anyhow::Result<()> {
  let raw = raw.trim();
  if raw.is_empty() {
    return Ok(());
  }

  if let Some(path) = raw.strip_prefix("sqlite://") {
    flags.dialect = Some("sqlite".into());
    flags.path = Some(normalize_file_url_path(path));
    return Ok(());
  }
  if let Some(path) = raw.strip_prefix("duckdb://") {
    flags.dialect = Some("duckdb".into());
    flags.path = Some(normalize_file_url_path(path));
    return Ok(());
  }
  if let Some(path) = raw.strip_prefix("file://") {
    flags.dialect = Some("file".into());
    flags.path = Some(normalize_file_url_path(path));
    return Ok(());
  }
  if let Some(path) = raw.strip_prefix("folder://") {
    flags.dialect = Some("folder".into());
    flags.path = Some(normalize_file_url_path(path));
    return Ok(());
  }

  let parsed = Url::parse(raw).map_err(|e| anyhow::anyhow!("invalid connection URL: {e}"))?;
  let scheme = parsed.scheme().to_ascii_lowercase();
  let dialect = match scheme.as_str() {
    "mysql" => "mysql",
    "mariadb" => "mariadb",
    "tidb" => "tidb",
    "postgres" | "postgresql" => "postgres",
    "cockroach" | "cockroachdb" => "cockroachdb",
    "clickhouse" => "clickhouse",
    "quack" => "quack",
    other => anyhow::bail!("unsupported URL scheme '{other}'"),
  };
  flags.dialect = Some(dialect.into());
  if dialect == "quack" {
    flags.uri = Some(raw.to_string());
    return Ok(());
  }
  if let Some(host) = parsed.host_str() {
    flags.host = Some(host.to_string());
  }
  if let Some(port) = parsed.port() {
    flags.port = Some(port.to_string());
  } else if flags.port.is_none() {
    flags.port = Some(default_port(dialect).into());
  }
  if !parsed.username().is_empty() {
    flags.username = Some(percent_decode(parsed.username()));
  }
  if let Some(password) = parsed.password() {
    flags.password = Some(percent_decode(password));
  }
  let db = parsed.path().trim_start_matches('/');
  if !db.is_empty() {
    flags.database = Some(percent_decode(db));
  }
  Ok(())
}

fn default_port(dialect: &str) -> &'static str {
  match dialect {
    "mysql" | "mariadb" => "3306",
    "tidb" => "4000",
    "postgres" => "5432",
    "cockroachdb" => "26257",
    "clickhouse" => "8123",
    _ => "",
  }
}

fn normalize_file_url_path(path: &str) -> String {
  let path = path.strip_prefix("//").unwrap_or(path);
  percent_decode(path)
}

fn percent_decode(input: &str) -> String {
  url::form_urlencoded::parse(format!("v={input}").as_bytes())
    .next()
    .map(|(_, v)| v.into_owned())
    .unwrap_or_else(|| input.to_string())
}

pub fn flags_to_config(flags: &ConnFlags) -> anyhow::Result<ConnectionConfig> {
  let dialect = flags
    .dialect
    .clone()
    .filter(|s| !s.trim().is_empty())
    .ok_or_else(|| {
      anyhow::anyhow!(
        "connection is required (pass --connection, --dialect, --url, or --path; list saved connections with `duckling connections`)"
      )
    })?;

  let ssh_enabled = flags.ssh_host.as_ref().map(|s| !s.trim().is_empty());
  let mut cfg = ConnectionConfig {
    dialect,
    path: flags.path.clone(),
    username: flags.username.clone(),
    password: flags.password.clone(),
    host: flags.host.clone(),
    port: flags.port.clone(),
    database: flags.database.clone(),
    cwd: flags.cwd.clone(),
    uri: flags.uri.clone(),
    token: flags.token.clone(),
    disable_ssl: flags.disable_ssl,
    glob: flags.glob.clone(),
    ssl_mode: flags.ssl_mode.clone(),
    ssh: None,
  };
  cfg = cfg.with_ssh_ex(
    ssh_enabled,
    flags.ssh_host.clone(),
    flags.ssh_port.clone(),
    flags.ssh_username.clone(),
    flags.ssh_password.clone(),
    flags.ssh_private_key_path.clone(),
    flags.ssh_passphrase.clone(),
    flags.ssh_host_key_policy.clone(),
  );
  Ok(cfg)
}

pub fn open_connection(
  flags: &ConnFlags,
) -> anyhow::Result<Box<dyn connector::dialect::Connection>> {
  let resolved = resolve_flags(flags)?;
  let cfg = flags_to_config(&resolved)?;
  connector::open(cfg)
}

pub fn public_conn_summary(flags: &ConnFlags) -> serde_json::Value {
  serde_json::json!({
    "connection": flags.connection,
    "dialect": flags.dialect,
    "path": flags.path,
    "host": flags.host,
    "port": flags.port,
    "database": flags.database,
    "username": flags.username,
    "uri": flags.uri,
    "cwd": flags.cwd,
    "ssl_mode": flags.ssl_mode,
    "ssh_host": flags.ssh_host,
  })
}

pub fn supported_dialects() -> Vec<&'static str> {
  vec![
    "duckdb",
    "sqlite",
    "mysql",
    "mariadb",
    "tidb",
    "postgres",
    "cockroachdb",
    "clickhouse",
    "file",
    "folder",
    "quack",
  ]
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_sqlite_and_postgres_urls() {
    let mut flags = ConnFlags {
      url: Some("sqlite:///tmp/demo.db".into()),
      ..Default::default()
    };
    apply_url(&mut flags, "sqlite:///tmp/demo.db").unwrap();
    assert_eq!(flags.dialect.as_deref(), Some("sqlite"));
    assert_eq!(flags.path.as_deref(), Some("/tmp/demo.db"));

    let mut pg = ConnFlags::default();
    apply_url(&mut pg, "postgres://alice:secret@db.local:5433/analytics").unwrap();
    assert_eq!(pg.dialect.as_deref(), Some("postgres"));
    assert_eq!(pg.host.as_deref(), Some("db.local"));
    assert_eq!(pg.port.as_deref(), Some("5433"));
    assert_eq!(pg.username.as_deref(), Some("alice"));
    assert_eq!(pg.password.as_deref(), Some("secret"));
    assert_eq!(pg.database.as_deref(), Some("analytics"));

    let mut maria = ConnFlags::default();
    apply_url(&mut maria, "mariadb://root@127.0.0.1/shop").unwrap();
    assert_eq!(maria.dialect.as_deref(), Some("mariadb"));
    assert_eq!(maria.port.as_deref(), Some("3306"));

    let mut tidb = ConnFlags::default();
    apply_url(&mut tidb, "tidb://root@127.0.0.1/app").unwrap();
    assert_eq!(tidb.dialect.as_deref(), Some("tidb"));
    assert_eq!(tidb.port.as_deref(), Some("4000"));

    let mut crdb = ConnFlags::default();
    apply_url(&mut crdb, "cockroachdb://root@127.0.0.1/defaultdb").unwrap();
    assert_eq!(crdb.dialect.as_deref(), Some("cockroachdb"));
    assert_eq!(crdb.port.as_deref(), Some("26257"));
  }

  #[test]
  fn infers_sqlite_from_path() {
    assert_eq!(
      infer_dialect_from_path("/tmp/app.sqlite").as_deref(),
      Some("sqlite")
    );
  }
}
