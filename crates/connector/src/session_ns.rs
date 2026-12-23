//! Editor session namespace: quoted SET/USE statements applied before a query.

tokio::task_local! {
  static EDITOR_SESSION: EditorSessionNs;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditorSessionNs {
  pub database: Option<String>,
  pub schema: Option<String>,
}

impl EditorSessionNs {
  pub fn is_empty(&self) -> bool {
    self.database.as_deref().unwrap_or("").trim().is_empty()
      && self.schema.as_deref().unwrap_or("").trim().is_empty()
  }
}

pub fn current_editor_session() -> Option<EditorSessionNs> {
  EDITOR_SESSION.try_with(|session| session.clone()).ok()
}

pub async fn with_editor_session<Fut, T>(session: EditorSessionNs, fut: Fut) -> T
where
  Fut: std::future::Future<Output = T>,
{
  if session.is_empty() {
    fut.await
  } else {
    EDITOR_SESSION.scope(session, fut).await
  }
}

pub fn quote_ident(name: &str, dialect: &str) -> String {
  let d = dialect.to_ascii_lowercase();
  if d == "mysql" || d == "mariadb" || d == "tidb" || d == "clickhouse" {
    format!("`{}`", name.replace('`', "``"))
  } else {
    format!("\"{}\"", name.replace('"', "\"\""))
  }
}

/// SQL that selects the active schema for dialects with a schema layer.
pub fn session_schema_sql(dialect: &str, schema: &str) -> Option<String> {
  let schema = schema.trim();
  if schema.is_empty() {
    return None;
  }
  let quoted = quote_ident(schema, dialect);
  match dialect.to_ascii_lowercase().as_str() {
    "postgres" | "cockroachdb" => {
      if schema.eq_ignore_ascii_case("public") {
        Some(format!("SET search_path TO {quoted}"))
      } else {
        Some(format!("SET search_path TO {quoted}, public"))
      }
    }
    "duckdb" => Some(format!("SET schema = {quoted}")),
    _ => None,
  }
}

/// SQL that selects the active catalog. DuckDB ignores connection-level database.
pub fn session_database_sql(dialect: &str, database: &str) -> Option<String> {
  let database = database.trim();
  if database.is_empty() {
    return None;
  }
  match dialect.to_ascii_lowercase().as_str() {
    "duckdb" => Some(format!("USE {}", quote_ident(database, dialect))),
    _ => None,
  }
}

pub fn duckdb_session_sql(session: &EditorSessionNs) -> Vec<String> {
  let mut sql = Vec::new();
  if let Some(database) = session.database.as_deref()
    && let Some(stmt) = session_database_sql("duckdb", database)
  {
    sql.push(stmt);
  }
  if let Some(schema) = session.schema.as_deref()
    && let Some(stmt) = session_schema_sql("duckdb", schema)
  {
    sql.push(stmt);
  }
  sql
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn quotes_identifiers() {
    assert_eq!(quote_ident("public", "postgres"), "\"public\"");
    assert_eq!(quote_ident("a\"b", "duckdb"), "\"a\"\"b\"");
    assert_eq!(quote_ident("a`b", "mysql"), "`a``b`");
  }

  #[test]
  fn builds_schema_sql() {
    assert_eq!(
      session_schema_sql("postgres", "sales").as_deref(),
      Some("SET search_path TO \"sales\", public")
    );
    assert_eq!(
      session_schema_sql("cockroachdb", "public").as_deref(),
      Some("SET search_path TO \"public\"")
    );
    assert_eq!(
      session_schema_sql("duckdb", "analytics").as_deref(),
      Some("SET schema = \"analytics\"")
    );
    assert_eq!(session_schema_sql("mysql", "app"), None);
    assert_eq!(session_schema_sql("postgres", "  "), None);
  }

  #[test]
  fn builds_duckdb_use() {
    assert_eq!(
      session_database_sql("duckdb", "warehouse").as_deref(),
      Some("USE \"warehouse\"")
    );
    assert_eq!(session_database_sql("postgres", "app"), None);
  }
}
