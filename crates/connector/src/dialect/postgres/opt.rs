//! CockroachDB catalog and SQL helpers on top of the Postgres wire protocol.

pub fn admin_database() -> &'static str {
  "defaultdb"
}

pub fn is_hidden_database(name: &str) -> bool {
  name.eq_ignore_ascii_case("system")
}

pub fn is_hidden_schema(name: &str) -> bool {
  matches!(
    name,
    "information_schema" | "pg_catalog" | "crdb_internal" | "pg_extension"
  ) || name.starts_with("pg_toast")
    || name.starts_with("pg_temp")
}

pub fn user_schema_predicate() -> &'static str {
  "table_schema <> 'information_schema' \
   AND table_schema <> 'pg_catalog' \
   AND table_schema <> 'crdb_internal' \
   AND table_schema <> 'pg_extension' \
   AND table_schema NOT LIKE 'pg_toast%' \
   AND table_schema NOT LIKE 'pg_temp%'"
}

pub fn normalize_ident(name: &str) -> String {
  name.to_ascii_lowercase()
}

pub fn quote_ident(name: &str) -> String {
  format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn page_sql(sql: &str, limit: usize, offset: usize) -> String {
  let inner = sql.trim().trim_end_matches(';');
  format!("SELECT * FROM ({inner}) AS duckling_page LIMIT {limit} OFFSET {offset}")
}

pub fn sample_sql(table: &str, limit: usize) -> String {
  format!(
    "SELECT * FROM {} TABLESAMPLE SYSTEM (1) LIMIT {limit}",
    quote_ident(table)
  )
}

pub fn explain_sql(sql: &str, analyze: bool) -> String {
  let inner = sql.trim().trim_end_matches(';');
  if analyze {
    format!("EXPLAIN ANALYZE {inner}")
  } else {
    format!("EXPLAIN {inner}")
  }
}

pub fn relation_name(qualified: &str) -> String {
  let parts: Vec<&str> = qualified
    .split('.')
    .map(str::trim)
    .filter(|p| !p.is_empty())
    .collect();
  if parts.len() >= 3 {
    parts[1..].join(".")
  } else {
    parts.join(".")
  }
}

pub fn databases_sql() -> &'static str {
  "SELECT datname FROM pg_database WHERE datname <> 'system'"
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn cockroach_round_01_admin_database() {
    assert_eq!(admin_database(), "defaultdb");
  }

  #[test]
  fn cockroach_round_02_hides_system_database() {
    assert!(is_hidden_database("system"));
    assert!(!is_hidden_database("defaultdb"));
  }

  #[test]
  fn cockroach_round_03_hides_internal_schemas() {
    assert!(is_hidden_schema("crdb_internal"));
    assert!(is_hidden_schema("pg_extension"));
    assert!(!is_hidden_schema("public"));
  }

  #[test]
  fn cockroach_round_04_schema_predicate() {
    assert!(user_schema_predicate().contains("crdb_internal"));
    assert!(user_schema_predicate().contains("pg_extension"));
  }

  #[test]
  fn cockroach_round_05_normalizes_unquoted_idents() {
    assert_eq!(normalize_ident("Items"), "items");
  }

  #[test]
  fn cockroach_round_06_quotes_double_quotes() {
    assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
  }

  #[test]
  fn cockroach_round_07_pages_limit_offset() {
    assert!(page_sql("SELECT 1", 5, 10).contains("LIMIT 5 OFFSET 10"));
  }

  #[test]
  fn cockroach_round_08_sample_tablesample() {
    assert!(sample_sql("items", 20).contains("TABLESAMPLE SYSTEM"));
  }

  #[test]
  fn cockroach_round_09_explain_analyze() {
    assert_eq!(explain_sql("SELECT 1;", true), "EXPLAIN ANALYZE SELECT 1");
  }

  #[test]
  fn cockroach_round_10_drops_catalog_from_path() {
    assert_eq!(relation_name("duckling.public.items"), "public.items");
    assert!(databases_sql().contains("system"));
  }
}
