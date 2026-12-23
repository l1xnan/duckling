//! Shared `Connection` checks. Embedded engines always run them; server
//! dialects call the same function only when a URL is configured.

use crate::cancel::CancelToken;
use crate::dialect::Connection;
use crate::dialect::capabilities::Caps;
use crate::utils::{ExportOptions, TreeNode};

pub struct ContractFixture<'a> {
  /// Unqualified table name used in SQL, the schema tree, and `all_columns`.
  pub table: &'a str,
  /// Argument to `show_column`. Qualify it when the dialect ignores the default schema.
  pub show_column: &'a str,
}

pub struct ParsedDbUrl {
  pub host: String,
  pub port: String,
  pub username: String,
  pub password: String,
  pub database: Option<String>,
}

pub fn contract_table_name() -> String {
  let raw = nanoid::nanoid!(8);
  let suffix: String = raw
    .chars()
    .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { 'a' })
    .collect();
  format!("duckling_items_{suffix}")
}

pub fn parse_db_url(raw: &str) -> anyhow::Result<ParsedDbUrl> {
  let url = url::Url::parse(raw).map_err(|e| anyhow::anyhow!("bad database url: {e}"))?;
  let host = url.host_str().unwrap_or("127.0.0.1").to_string();
  let port = match url.port() {
    Some(port) => port.to_string(),
    None => match url.scheme() {
      "mysql" => "3306".to_string(),
      "http" | "https" | "clickhouse" => "8123".to_string(),
      _ => "5432".to_string(),
    },
  };
  let database = url.path().trim_start_matches('/').to_string();
  let database = if database.is_empty() {
    None
  } else {
    Some(database)
  };
  Ok(ParsedDbUrl {
    host,
    port,
    username: url.username().to_string(),
    password: url.password().unwrap_or("").to_string(),
    database,
  })
}

fn tree_contains(node: &TreeNode, name: &str) -> bool {
  if node.name == name {
    return true;
  }
  node
    .children
    .as_ref()
    .is_some_and(|children| children.iter().any(|child| tree_contains(child, name)))
}

/// Assumes `fixture.table` already contains two rows: `(1, 'a', 1.5)` and `(2, 'b', 2.5)`.
pub async fn run_core_contract(conn: &dyn Connection, fixture: &ContractFixture<'_>) {
  let table = fixture.table;
  let select = format!("SELECT id, name, score FROM {table} ORDER BY id");

  let res = conn.query(&select, 0, 0).await.unwrap();
  assert_eq!(res.batch.num_rows(), 2);
  assert_eq!(res.batch.num_columns(), 3);
  assert!(conn.capabilities().contains(Caps::QUERY));
  assert!(conn.capabilities().contains(Caps::METADATA));

  let page = conn
    .paging_query(
      &format!("SELECT id, name FROM {table} ORDER BY id"),
      Some(1),
      Some(0),
    )
    .await
    .unwrap();
  assert_eq!(page.batch.num_rows(), 1);
  assert_eq!(page.total, 2);

  let count = conn
    .query_count(&format!("SELECT count(*) FROM {table}"))
    .await
    .unwrap();
  assert_eq!(count, 2);

  let tree = conn.get_db().await.unwrap();
  assert_eq!(tree.node_type, "root");
  assert!(
    tree_contains(&tree, table),
    "schema tree is missing {table}"
  );

  let cols = conn.show_column(None, fixture.show_column).await.unwrap();
  assert!(cols.batch.num_rows() >= 3);

  let meta = conn.all_columns().await.unwrap();
  assert!(meta.iter().any(|item| item.table == table));

  let n = conn.table_row_count(table, "id = 1").await.unwrap();
  assert_eq!(n, 1);

  let out = std::env::temp_dir().join(format!("duckling_contract_{}.csv", nanoid::nanoid!(6)));
  conn
    .export(
      &select,
      out.to_str().unwrap(),
      "csv",
      &ExportOptions {
        header: Some(true),
        ..Default::default()
      },
      None,
    )
    .await
    .unwrap();
  let content = std::fs::read_to_string(&out).unwrap();
  assert!(content.contains("id") || content.contains('1'));
  assert!(content.contains('a'));
  let _ = std::fs::remove_file(&out);

  let cancelled = std::env::temp_dir().join(format!(
    "duckling_contract_cancel_{}.csv",
    nanoid::nanoid!(6)
  ));
  let token = CancelToken::new();
  token.cancel();
  let err = match conn
    .export(
      &format!("SELECT id, name FROM {table}"),
      cancelled.to_str().unwrap(),
      "csv",
      &ExportOptions::default(),
      Some(&token),
    )
    .await
  {
    Ok(_) => panic!("expected cancelled"),
    Err(err) => err,
  };
  assert!(
    err.to_string().to_ascii_lowercase().contains("cancel"),
    "got {err}"
  );
  let _ = std::fs::remove_file(cancelled);
}

#[cfg(test)]
mod tests {
  use super::parse_db_url;

  #[test]
  fn parses_server_urls() {
    let pg = parse_db_url("postgres://duckling:secret@127.0.0.1:5432/app").unwrap();
    assert_eq!(pg.host, "127.0.0.1");
    assert_eq!(pg.port, "5432");
    assert_eq!(pg.username, "duckling");
    assert_eq!(pg.password, "secret");
    assert_eq!(pg.database.as_deref(), Some("app"));

    let mysql = parse_db_url("mysql://root:pw@db.internal/shop").unwrap();
    assert_eq!(mysql.port, "3306");
    assert_eq!(mysql.database.as_deref(), Some("shop"));

    let ch = parse_db_url("http://default:@localhost/analytics").unwrap();
    assert_eq!(ch.port, "8123");
    assert_eq!(ch.database.as_deref(), Some("analytics"));
  }
}
