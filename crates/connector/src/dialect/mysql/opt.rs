//! Dialect-specific catalog and SQL helpers for MariaDB and TiDB.

pub fn mariadb_hidden_schemas() -> &'static [&'static str] {
  &[
    "information_schema",
    "performance_schema",
    "mysql",
    "sys",
  ]
}

pub fn tidb_hidden_schemas() -> &'static [&'static str] {
  &[
    "information_schema",
    "performance_schema",
    "mysql",
    "sys",
    "metrics_schema",
    "lightning_task_info",
  ]
}

pub fn hidden_schemas(dialect: &str) -> &'static [&'static str] {
  match dialect {
    "tidb" => tidb_hidden_schemas(),
    "mariadb" => mariadb_hidden_schemas(),
    _ => &[],
  }
}

pub fn is_hidden_schema(dialect: &str, name: &str) -> bool {
  hidden_schemas(dialect)
    .iter()
    .any(|schema| name.eq_ignore_ascii_case(schema))
}

pub fn table_kind(table_type: &str) -> &'static str {
  match table_type.to_ascii_uppercase().as_str() {
    "BASE TABLE" | "SEQUENCE" | "SYSTEM VERSIONED" => "table",
    _ => "view",
  }
}

pub fn tables_sql(dialect: &str) -> String {
  let hidden = hidden_schemas(dialect)
    .iter()
    .map(|s| format!("'{s}'"))
    .collect::<Vec<_>>()
    .join(", ");
  let filter = if hidden.is_empty() {
    String::new()
  } else {
    format!("where TABLE_SCHEMA not in ({hidden})")
  };
  format!(
    "select TABLE_SCHEMA as table_schema, TABLE_NAME as table_name, TABLE_TYPE as table_type, \
     if(TABLE_TYPE='BASE TABLE' OR TABLE_TYPE='SEQUENCE' OR TABLE_TYPE='SYSTEM VERSIONED', 'table', 'view') as type, \
     CAST(round(((data_length + IFNULL(index_length, 0)) / 1024 / 1024)) AS UNSIGNED) AS size \
     from information_schema.tables {filter}"
  )
}

pub fn columns_sql(dialect: &str) -> String {
  let hidden = hidden_schemas(dialect)
    .iter()
    .map(|s| format!("'{s}'"))
    .collect::<Vec<_>>()
    .join(", ");
  if hidden.is_empty() {
    "SELECT table_schema, table_name, column_name, column_type FROM information_schema.columns ORDER BY table_schema, table_name, ordinal_position".into()
  } else {
    format!(
      "SELECT table_schema, table_name, column_name, column_type FROM information_schema.columns WHERE table_schema NOT IN ({hidden}) ORDER BY table_schema, table_name, ordinal_position"
    )
  }
}

pub fn session_init_sql(dialect: &str) -> &'static [&'static str] {
  match dialect {
    "mariadb" => &["SET NAMES utf8mb4", "SET SESSION sql_mode = CONCAT(@@sql_mode, ',STRICT_TRANS_TABLES')"],
    "tidb" => &["SET NAMES utf8mb4", "SET SESSION tidb_enable_collect_execution_info = 0"],
    _ => &[],
  }
}

pub fn quote_ident(name: &str) -> String {
  format!("`{}`", name.replace('`', "``"))
}

pub fn explain_sql(sql: &str, analyze: bool) -> String {
  let inner = sql.trim().trim_end_matches(';');
  if analyze {
    format!("EXPLAIN ANALYZE {inner}")
  } else {
    format!("EXPLAIN {inner}")
  }
}

pub fn sample_sql(table: &str, limit: usize) -> String {
  format!("SELECT * FROM {} ORDER BY RAND() LIMIT {limit}", quote_ident(table))
}

pub fn page_sql(sql: &str, limit: usize, offset: usize) -> String {
  let inner = sql.trim().trim_end_matches(';');
  format!("SELECT * FROM ({inner}) AS duckling_page LIMIT {limit} OFFSET {offset}")
}

pub fn escape_like(value: &str) -> String {
  value
    .replace('\\', "\\\\")
    .replace('%', "\\%")
    .replace('_', "\\_")
}

pub fn sequences_sql() -> &'static str {
  "SELECT SEQUENCE_SCHEMA, SEQUENCE_NAME FROM information_schema.SEQUENCES"
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn mariadb_round_01_hides_system_schemas() {
    assert!(is_hidden_schema("mariadb", "mysql"));
    assert!(!is_hidden_schema("mariadb", "shop"));
  }

  #[test]
  fn mariadb_round_02_sequences_are_tables() {
    assert_eq!(table_kind("SEQUENCE"), "table");
    assert_eq!(table_kind("VIEW"), "view");
  }

  #[test]
  fn mariadb_round_03_tables_sql_filters_system_schemas() {
    let sql = tables_sql("mariadb");
    assert!(sql.contains("information_schema.tables"));
    assert!(sql.contains("'mysql'"));
    assert!(sql.contains("SEQUENCE"));
  }

  #[test]
  fn mariadb_round_04_columns_sql_skips_system_schemas() {
    assert!(columns_sql("mariadb").contains("NOT IN"));
  }

  #[test]
  fn mariadb_round_05_session_uses_utf8mb4() {
    assert!(session_init_sql("mariadb").iter().any(|s| s.contains("utf8mb4")));
  }

  #[test]
  fn mariadb_round_06_quotes_backticks() {
    assert_eq!(quote_ident("a`b"), "`a``b`");
  }

  #[test]
  fn mariadb_round_07_explain_analyze() {
    assert_eq!(explain_sql("SELECT 1;", true), "EXPLAIN ANALYZE SELECT 1");
  }

  #[test]
  fn mariadb_round_08_sample_uses_rand() {
    assert!(sample_sql("items", 10).contains("RAND()"));
  }

  #[test]
  fn mariadb_round_09_pages_with_limit_offset() {
    assert!(page_sql("SELECT id FROM items", 10, 20).contains("LIMIT 10 OFFSET 20"));
  }

  #[test]
  fn mariadb_round_10_escapes_like_wildcards() {
    assert_eq!(escape_like("a%b_c"), "a\\%b\\_c");
    assert!(sequences_sql().contains("SEQUENCES"));
  }

  #[test]
  fn tidb_round_01_default_hidden_metrics_schema() {
    assert!(is_hidden_schema("tidb", "METRICS_SCHEMA"));
    assert!(is_hidden_schema("tidb", "lightning_task_info"));
  }

  #[test]
  fn tidb_round_02_system_versioned_is_table() {
    assert_eq!(table_kind("SYSTEM VERSIONED"), "table");
  }

  #[test]
  fn tidb_round_03_tables_sql_hides_metrics() {
    assert!(tables_sql("tidb").contains("'metrics_schema'"));
  }

  #[test]
  fn tidb_round_04_columns_sql_hides_metrics() {
    assert!(columns_sql("tidb").contains("'metrics_schema'"));
  }

  #[test]
  fn tidb_round_05_session_disables_exec_info() {
    assert!(session_init_sql("tidb")
      .iter()
      .any(|s| s.contains("tidb_enable_collect_execution_info")));
  }

  #[test]
  fn tidb_round_06_quotes_backticks() {
    assert_eq!(quote_ident("orders"), "`orders`");
  }

  #[test]
  fn tidb_round_07_explain_without_analyze() {
    assert_eq!(explain_sql("SELECT 1", false), "EXPLAIN SELECT 1");
  }

  #[test]
  fn tidb_round_08_sample_limit() {
    assert!(sample_sql("t", 5).ends_with("LIMIT 5"));
  }

  #[test]
  fn tidb_round_09_page_wraps_subquery() {
    assert!(page_sql("SELECT 1", 2, 3).contains("duckling_page"));
  }

  #[test]
  fn tidb_round_10_like_escape_backslash() {
    assert_eq!(escape_like("a\\b"), "a\\\\b");
  }
}
