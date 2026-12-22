//! Cassandra CQL catalog and paging helpers.

pub const PAGE_SIZE: i32 = 256;

pub fn is_system_keyspace(name: &str) -> bool {
  name.starts_with("system")
}

pub fn quote_ident(name: &str) -> String {
  format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn literal(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

pub fn tables_sql() -> &'static str {
  "SELECT keyspace_name, table_name FROM system_schema.tables"
}

pub fn columns_sql(keyspace: &str, table: &str) -> String {
  format!(
    "SELECT column_name, type FROM system_schema.columns WHERE keyspace_name = {} AND table_name = {}",
    literal(keyspace),
    literal(table)
  )
}

pub fn page_limit_sql(sql: &str, limit: usize) -> String {
  let page = sql.trim().trim_end_matches(';');
  if page.to_ascii_uppercase().contains(" LIMIT ") {
    page.to_string()
  } else {
    format!("{page} LIMIT {limit}")
  }
}

pub fn offset_window(limit: usize, offset: usize) -> usize {
  limit.saturating_add(offset)
}

pub fn count_sql(table: &str) -> String {
  format!("SELECT COUNT(*) FROM {table}")
}

pub fn keyspaces_sql() -> &'static str {
  "SELECT keyspace_name FROM system_schema.keyspaces"
}

pub fn consistency() -> &'static str {
  "LOCAL_ONE"
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn cassandra_round_01_page_size() {
    assert_eq!(PAGE_SIZE, 256);
  }

  #[test]
  fn cassandra_round_02_hides_system_keyspaces() {
    assert!(is_system_keyspace("system_schema"));
    assert!(!is_system_keyspace("analytics"));
  }

  #[test]
  fn cassandra_round_03_quotes_identifiers() {
    assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
  }

  #[test]
  fn cassandra_round_04_escapes_literals() {
    assert_eq!(literal("O'Neil"), "'O''Neil'");
  }

  #[test]
  fn cassandra_round_05_tables_from_system_schema() {
    assert!(tables_sql().contains("system_schema.tables"));
  }

  #[test]
  fn cassandra_round_06_columns_query() {
    assert!(columns_sql("ks", "t").contains("system_schema.columns"));
  }

  #[test]
  fn cassandra_round_07_adds_limit() {
    assert_eq!(page_limit_sql("SELECT * FROM t", 10), "SELECT * FROM t LIMIT 10");
  }

  #[test]
  fn cassandra_round_08_offset_window() {
    assert_eq!(offset_window(10, 20), 30);
  }

  #[test]
  fn cassandra_round_09_count_sql() {
    assert_eq!(count_sql("ks.t"), "SELECT COUNT(*) FROM ks.t");
  }

  #[test]
  fn cassandra_round_10_local_one_and_keyspaces() {
    assert_eq!(consistency(), "LOCAL_ONE");
    assert!(keyspaces_sql().contains("keyspaces"));
  }
}
