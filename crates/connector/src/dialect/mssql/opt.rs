//! SQL Server identifier, paging, and catalog helpers.

pub fn quote_ident(name: &str) -> String {
  format!("[{}]", name.replace(']', "]]"))
}

pub fn strip_order_by(sql: &str) -> String {
  let inner = sql.trim().trim_end_matches(';');
  let upper = inner.to_ascii_uppercase();
  if let Some(idx) = upper.rfind(" ORDER BY ") {
    inner[..idx].trim().to_string()
  } else {
    inner.to_string()
  }
}

pub fn page_sql(sql: &str, limit: Option<usize>, offset: Option<usize>) -> String {
  let inner = strip_order_by(sql);
  let offset = offset.unwrap_or(0);
  match limit {
    Some(limit) => format!(
      "SELECT * FROM ({inner}) AS duckling_page ORDER BY (SELECT NULL) OFFSET {offset} ROWS FETCH NEXT {limit} ROWS ONLY"
    ),
    None if offset > 0 => format!(
      "SELECT * FROM ({inner}) AS duckling_page ORDER BY (SELECT NULL) OFFSET {offset} ROWS ONLY"
    ),
    None => inner,
  }
}

pub fn count_wrap(sql: &str) -> String {
  let inner = strip_order_by(sql);
  format!("SELECT COUNT(*) FROM ({inner}) AS duckling_count")
}

pub fn databases_sql() -> &'static str {
  "SELECT name FROM sys.databases WHERE database_id > 4 ORDER BY name"
}

pub fn default_schema() -> &'static str {
  "dbo"
}

pub fn sample_sql(table: &str, limit: usize) -> String {
  format!("SELECT TOP {limit} * FROM {} ORDER BY NEWID()", quote_ident(table))
}

pub fn text_cast(column: &str) -> String {
  format!("CAST({} AS NVARCHAR(MAX))", quote_ident(column))
}

pub fn is_hidden_schema(name: &str) -> bool {
  matches!(
    name.to_ascii_lowercase().as_str(),
    "sys" | "information_schema" | "guest"
  )
}

pub fn tables_sql() -> &'static str {
  "SELECT TABLE_CATALOG, TABLE_SCHEMA, TABLE_NAME, TABLE_TYPE, \
   CASE WHEN TABLE_TYPE = 'BASE TABLE' THEN 'table' ELSE 'view' END AS type \
   FROM INFORMATION_SCHEMA.TABLES \
   WHERE TABLE_SCHEMA NOT IN ('sys', 'INFORMATION_SCHEMA', 'guest') \
   ORDER BY TABLE_SCHEMA, TABLE_TYPE, TABLE_NAME"
}

pub fn browse_sql(table: &str, where_: &str, order_by: &str, limit: usize, offset: usize) -> String {
  let order = if order_by.trim().is_empty() {
    "(SELECT NULL)".to_string()
  } else {
    order_by.to_string()
  };
  let mut sql = format!("SELECT * FROM {} ", quote_table(table));
  if !where_.trim().is_empty() {
    sql.push_str("WHERE ");
    sql.push_str(where_);
    sql.push(' ');
  }
  sql.push_str("ORDER BY ");
  sql.push_str(&order);
  if limit != 0 || offset != 0 {
    sql.push_str(&format!(" OFFSET {offset} ROWS"));
    if limit != 0 {
      sql.push_str(&format!(" FETCH NEXT {limit} ROWS ONLY"));
    }
  }
  sql
}

fn quote_table(table: &str) -> String {
  table
    .split('.')
    .filter(|p| !p.is_empty())
    .map(quote_ident)
    .collect::<Vec<_>>()
    .join(".")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn mssql_round_01_quotes_brackets() {
    assert_eq!(quote_ident("a]b"), "[a]]b]");
  }

  #[test]
  fn mssql_round_02_offset_fetch() {
    let sql = page_sql("SELECT id FROM items ORDER BY id", Some(10), Some(20));
    assert!(sql.contains("OFFSET 20 ROWS"));
    assert!(sql.contains("FETCH NEXT 10 ROWS ONLY"));
    assert!(!sql.contains("ORDER BY id"));
  }

  #[test]
  fn mssql_round_03_count_alias() {
    assert!(count_wrap("SELECT 1;").contains("AS duckling_count"));
  }

  #[test]
  fn mssql_round_04_hides_system_databases() {
    assert!(databases_sql().contains("database_id > 4"));
  }

  #[test]
  fn mssql_round_05_default_schema_dbo() {
    assert_eq!(default_schema(), "dbo");
  }

  #[test]
  fn mssql_round_06_sample_top_newid() {
    assert!(sample_sql("items", 7).contains("TOP 7"));
    assert!(sample_sql("items", 7).contains("NEWID()"));
  }

  #[test]
  fn mssql_round_07_nvarchar_cast() {
    assert!(text_cast("name").contains("NVARCHAR(MAX)"));
  }

  #[test]
  fn mssql_round_08_hides_sys_schema() {
    assert!(is_hidden_schema("sys"));
    assert!(!is_hidden_schema("dbo"));
  }

  #[test]
  fn mssql_round_09_tables_sql_filters_sys() {
    assert!(tables_sql().contains("TABLE_SCHEMA NOT IN"));
  }

  #[test]
  fn mssql_round_10_browse_requires_order_by() {
    let sql = browse_sql("dbo.items", "id = 1", "", 10, 0);
    assert!(sql.contains("ORDER BY (SELECT NULL)"));
    assert!(sql.contains("FETCH NEXT 10 ROWS ONLY"));
  }
}
