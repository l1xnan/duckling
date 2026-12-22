use serde_json::{Map, Value};

use crate::dialect::Connection;
use crate::utils::{TableIndex, TableRelation, batch_to_preview_rows};

pub async fn table_indexes<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableIndex>> {
  let (schema, table) = split_table(schema, table);
  match conn.dialect() {
    "sqlite" => sqlite_indexes(conn, &table).await,
    "duckdb" => duckdb_indexes(conn, schema.as_deref(), &table).await,
    "postgres" | "cockroachdb" => postgres_indexes(conn, schema.as_deref(), &table).await,
    "mysql" | "mariadb" | "tidb" => mysql_indexes(conn, schema.as_deref(), &table).await,
    _ => Ok(vec![]),
  }
}

pub async fn table_relations<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableRelation>> {
  let (schema, table) = split_table(schema, table);
  match conn.dialect() {
    "sqlite" => sqlite_relations(conn, &table).await,
    "duckdb" => duckdb_relations(conn, schema.as_deref(), &table).await,
    "postgres" | "cockroachdb" => postgres_relations(conn, schema.as_deref(), &table, false).await,
    "mysql" | "mariadb" | "tidb" => mysql_relations(conn, schema.as_deref(), &table, false).await,
    _ => Ok(vec![]),
  }
}

pub async fn table_referrers<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableRelation>> {
  let (schema, table) = split_table(schema, table);
  match conn.dialect() {
    "sqlite" => sqlite_referrers(conn, &table).await,
    "duckdb" => duckdb_referrers(conn, schema.as_deref(), &table).await,
    "postgres" | "cockroachdb" => postgres_relations(conn, schema.as_deref(), &table, true).await,
    "mysql" | "mariadb" | "tidb" => mysql_relations(conn, schema.as_deref(), &table, true).await,
    _ => Ok(vec![]),
  }
}

pub async fn table_ddl<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Option<String>> {
  let (schema, table) = split_table(schema, table);
  match conn.dialect() {
    "sqlite" => sqlite_ddl(conn, &table).await,
    "duckdb" => duckdb_ddl(conn, schema.as_deref(), &table).await,
    "postgres" | "cockroachdb" => postgres_ddl(conn, schema.as_deref(), &table).await,
    "mysql" | "mariadb" | "tidb" => mysql_ddl(conn, schema.as_deref(), &table).await,
    _ => Ok(None),
  }
}

fn split_table(schema: Option<&str>, table: &str) -> (Option<String>, String) {
  if let Some(schema) = schema.map(str::trim).filter(|value| !value.is_empty()) {
    return (Some(schema.to_string()), table.to_string());
  }
  if let Some((schema, name)) = table.split_once('.')
    && !schema.is_empty()
    && !name.is_empty()
    && !name.contains('.')
  {
    return (Some(schema.to_string()), name.to_string());
  }
  (None, table.to_string())
}

fn sql_literal(value: &str) -> String {
  format!("'{}'", value.replace('\'', "''"))
}

async fn query_rows<C: Connection + ?Sized>(
  conn: &C,
  sql: &str,
) -> anyhow::Result<Vec<Map<String, Value>>> {
  let raw = conn.query(sql, 0, 0).await?;
  Ok(batch_to_preview_rows(&raw.batch)?.rows)
}

fn cell(row: &Map<String, Value>, keys: &[&str]) -> String {
  for key in keys {
    if let Some(value) = row.get(*key).or_else(|| {
      row
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, value)| value)
    }) {
      return match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string().trim_matches('"').to_string(),
      };
    }
  }
  String::new()
}

fn cell_bool(row: &Map<String, Value>, keys: &[&str]) -> bool {
  matches!(
    cell(row, keys).to_ascii_lowercase().as_str(),
    "1" | "true" | "t" | "yes" | "unique"
  )
}

async fn sqlite_indexes<C: Connection + ?Sized>(
  conn: &C,
  table: &str,
) -> anyhow::Result<Vec<TableIndex>> {
  let list_sql = format!("SELECT * FROM pragma_index_list({})", sql_literal(table));
  let mut indexes = Vec::new();
  for row in query_rows(conn, &list_sql).await? {
    let name = cell(&row, &["name"]);
    if name.is_empty() {
      continue;
    }
    let info_sql = format!("SELECT * FROM pragma_index_info({})", sql_literal(&name));
    let columns = query_rows(conn, &info_sql)
      .await?
      .into_iter()
      .map(|info| cell(&info, &["name"]))
      .filter(|col| !col.is_empty())
      .collect();
    indexes.push(TableIndex {
      name,
      unique: cell_bool(&row, &["unique"]),
      columns,
      sql: None,
    });
  }
  Ok(indexes)
}

async fn sqlite_relations<C: Connection + ?Sized>(
  conn: &C,
  table: &str,
) -> anyhow::Result<Vec<TableRelation>> {
  let mut relations = Vec::new();
  let pk_sql = format!("SELECT * FROM pragma_table_info({})", sql_literal(table));
  let pk_cols: Vec<String> = query_rows(conn, &pk_sql)
    .await?
    .into_iter()
    .filter(|row| cell(row, &["pk"]) != "0" && !cell(row, &["pk"]).is_empty())
    .map(|row| cell(&row, &["name"]))
    .collect();
  if !pk_cols.is_empty() {
    relations.push(TableRelation {
      kind: "primary_key".into(),
      columns: pk_cols,
      ..TableRelation::default()
    });
  }
  let fk_sql = format!(
    "SELECT * FROM pragma_foreign_key_list({})",
    sql_literal(table)
  );
  relations.extend(sqlite_fk_rows(query_rows(conn, &fk_sql).await?, None));
  Ok(relations)
}

async fn sqlite_referrers<C: Connection + ?Sized>(
  conn: &C,
  table: &str,
) -> anyhow::Result<Vec<TableRelation>> {
  let sql = "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'";
  let mut out = Vec::new();
  for row in query_rows(conn, sql).await? {
    let from_table = cell(&row, &["name"]);
    if from_table.is_empty() {
      continue;
    }
    let fk_sql = format!(
      "SELECT * FROM pragma_foreign_key_list({})",
      sql_literal(&from_table)
    );
    for mut rel in sqlite_fk_rows(query_rows(conn, &fk_sql).await?, Some(from_table.clone())) {
      if rel.ref_table.as_deref() == Some(table) {
        rel.kind = "referenced_by".into();
        rel.name = Some(from_table.clone());
        rel.ref_table = Some(from_table.clone());
        rel.ref_schema = None;
        out.push(rel);
      }
    }
  }
  Ok(out)
}

fn sqlite_fk_rows(rows: Vec<Map<String, Value>>, from_table: Option<String>) -> Vec<TableRelation> {
  let mut grouped: Vec<TableRelation> = Vec::new();
  for row in rows {
    let id = cell(&row, &["id"]);
    let from = cell(&row, &["from"]);
    let to = cell(&row, &["to"]);
    if let Some(existing) = grouped
      .iter_mut()
      .find(|rel| rel.name.as_deref() == Some(&id))
    {
      if !from.is_empty() {
        existing.columns.push(from);
      }
      if !to.is_empty() {
        existing.ref_columns.push(to);
      }
      continue;
    }
    grouped.push(TableRelation {
      kind: "foreign_key".into(),
      name: Some(id),
      columns: if from_table.is_some() {
        vec![from]
      } else {
        vec![from]
      },
      ref_table: Some(cell(&row, &["table"])),
      ref_columns: vec![to],
      on_update: Some(cell(&row, &["on_update"])).filter(|v| !v.is_empty()),
      on_delete: Some(cell(&row, &["on_delete"])).filter(|v| !v.is_empty()),
      ref_schema: from_table.clone(),
    });
  }
  grouped
}

async fn sqlite_ddl<C: Connection + ?Sized>(
  conn: &C,
  table: &str,
) -> anyhow::Result<Option<String>> {
  let sql = format!(
    "SELECT sql FROM sqlite_master WHERE type IN ('table', 'view') AND name = {}",
    sql_literal(table)
  );
  Ok(
    query_rows(conn, &sql)
      .await?
      .into_iter()
      .map(|row| cell(&row, &["sql"]))
      .find(|sql| !sql.is_empty()),
  )
}

async fn duckdb_indexes<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableIndex>> {
  let mut sql = format!(
    "SELECT index_name, is_unique, sql FROM duckdb_indexes() WHERE table_name = {}",
    sql_literal(table)
  );
  if let Some(schema) = schema {
    sql.push_str(&format!(" AND schema_name = {}", sql_literal(schema)));
  }
  let mut indexes = Vec::new();
  for row in query_rows(conn, &sql).await.unwrap_or_default() {
    indexes.push(TableIndex {
      name: cell(&row, &["index_name", "name"]),
      unique: cell_bool(&row, &["is_unique", "unique"]),
      columns: vec![],
      sql: Some(cell(&row, &["sql"])).filter(|v| !v.is_empty()),
    });
  }
  Ok(indexes)
}

async fn duckdb_relations<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableRelation>> {
  let mut sql = format!(
    "SELECT constraint_type, constraint_text, constraint_column_names FROM duckdb_constraints() WHERE table_name = {}",
    sql_literal(table)
  );
  if let Some(schema) = schema {
    sql.push_str(&format!(" AND schema_name = {}", sql_literal(schema)));
  }
  let mut relations = Vec::new();
  for row in query_rows(conn, &sql).await.unwrap_or_default() {
    let kind = cell(&row, &["constraint_type"]).to_ascii_lowercase();
    let columns = parse_duckdb_list(&cell(&row, &["constraint_column_names"]));
    relations.push(TableRelation {
      kind,
      columns,
      name: Some(cell(&row, &["constraint_text"])).filter(|v| !v.is_empty()),
      ..TableRelation::default()
    });
  }
  Ok(relations)
}

async fn duckdb_referrers<C: Connection + ?Sized>(
  conn: &C,
  _schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableRelation>> {
  let sql = format!(
    "SELECT table_name, constraint_type, constraint_text, constraint_column_names FROM duckdb_constraints() WHERE constraint_type = 'FOREIGN KEY' AND constraint_text LIKE {}",
    sql_literal(&format!("%{}%", table.replace('%', "\\%")))
  );
  let mut out = Vec::new();
  for row in query_rows(conn, &sql).await.unwrap_or_default() {
    out.push(TableRelation {
      kind: "referenced_by".into(),
      name: Some(cell(&row, &["table_name"])),
      columns: parse_duckdb_list(&cell(&row, &["constraint_column_names"])),
      ref_table: Some(cell(&row, &["table_name"])),
      ref_columns: vec![],
      ..TableRelation::default()
    });
  }
  Ok(out)
}

fn parse_duckdb_list(raw: &str) -> Vec<String> {
  raw
    .trim()
    .trim_start_matches('[')
    .trim_end_matches(']')
    .split(',')
    .map(|part| part.trim().trim_matches('\'').trim_matches('"').to_string())
    .filter(|part| !part.is_empty())
    .collect()
}

async fn duckdb_ddl<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Option<String>> {
  let mut sql = format!(
    "SELECT sql FROM duckdb_tables() WHERE table_name = {}",
    sql_literal(table)
  );
  if let Some(schema) = schema {
    sql.push_str(&format!(" AND schema_name = {}", sql_literal(schema)));
  }
  Ok(
    query_rows(conn, &sql)
      .await
      .unwrap_or_default()
      .into_iter()
      .map(|row| cell(&row, &["sql"]))
      .find(|sql| !sql.is_empty()),
  )
}

async fn postgres_indexes<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableIndex>> {
  let schema = schema.unwrap_or("public");
  let sql = format!(
    "SELECT indexname, indexdef FROM pg_indexes WHERE schemaname = {} AND tablename = {}",
    sql_literal(schema),
    sql_literal(table)
  );
  let mut indexes = Vec::new();
  for row in query_rows(conn, &sql).await? {
    let def = cell(&row, &["indexdef"]);
    indexes.push(TableIndex {
      name: cell(&row, &["indexname"]),
      unique: def.to_ascii_uppercase().contains("UNIQUE"),
      columns: vec![],
      sql: Some(def).filter(|v| !v.is_empty()),
    });
  }
  Ok(indexes)
}

async fn postgres_relations<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
  inbound: bool,
) -> anyhow::Result<Vec<TableRelation>> {
  let schema = schema.unwrap_or("public");
  let sql = if inbound {
    format!(
      "SELECT tc.constraint_name, tc.constraint_type, kcu.column_name, kcu.table_schema, kcu.table_name, ccu.column_name AS ref_column \
       FROM information_schema.table_constraints tc \
       JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema \
       JOIN information_schema.constraint_column_usage ccu ON ccu.constraint_name = tc.constraint_name AND ccu.table_schema = tc.table_schema \
       WHERE tc.constraint_type = 'FOREIGN KEY' AND ccu.table_schema = {} AND ccu.table_name = {}",
      sql_literal(schema),
      sql_literal(table)
    )
  } else {
    format!(
      "SELECT tc.constraint_name, tc.constraint_type, kcu.column_name, ccu.table_schema AS ref_schema, ccu.table_name AS ref_table, ccu.column_name AS ref_column \
       FROM information_schema.table_constraints tc \
       LEFT JOIN information_schema.key_column_usage kcu ON tc.constraint_name = kcu.constraint_name AND tc.table_schema = kcu.table_schema \
       LEFT JOIN information_schema.constraint_column_usage ccu ON ccu.constraint_name = tc.constraint_name AND ccu.table_schema = tc.table_schema \
       WHERE tc.table_schema = {} AND tc.table_name = {}",
      sql_literal(schema),
      sql_literal(table)
    )
  };
  Ok(group_constraint_rows(
    query_rows(conn, &sql).await?,
    inbound,
  ))
}

async fn postgres_ddl<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Option<String>> {
  let schema = schema.unwrap_or("public");
  let sql = format!(
    "SELECT format('CREATE TABLE %I.%I (%s);', n.nspname, c.relname, string_agg(format('%I %s', a.attname, pg_catalog.format_type(a.atttypid, a.atttypmod)), ', ' ORDER BY a.attnum)) AS ddl \
     FROM pg_class c \
     JOIN pg_namespace n ON n.oid = c.relnamespace \
     JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
     WHERE n.nspname = {} AND c.relname = {} \
     GROUP BY n.nspname, c.relname",
    sql_literal(schema),
    sql_literal(table)
  );
  Ok(
    query_rows(conn, &sql)
      .await?
      .into_iter()
      .map(|row| cell(&row, &["ddl"]))
      .find(|sql| !sql.is_empty()),
  )
}

async fn mysql_indexes<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Vec<TableIndex>> {
  let target = mysql_table_ref(conn, schema, table);
  let sql = format!("SHOW INDEX FROM {target}");
  let mut indexes: Vec<TableIndex> = Vec::new();
  for row in query_rows(conn, &sql).await? {
    let name = cell(&row, &["Key_name", "key_name"]);
    let column = cell(&row, &["Column_name", "column_name"]);
    if let Some(existing) = indexes.iter_mut().find(|idx| idx.name == name) {
      if !column.is_empty() {
        existing.columns.push(column);
      }
      continue;
    }
    indexes.push(TableIndex {
      name,
      unique: cell(&row, &["Non_unique", "non_unique"]) == "0",
      columns: if column.is_empty() {
        vec![]
      } else {
        vec![column]
      },
      sql: None,
    });
  }
  Ok(indexes)
}

async fn mysql_relations<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
  inbound: bool,
) -> anyhow::Result<Vec<TableRelation>> {
  let sql = if inbound {
    format!(
      "SELECT CONSTRAINT_NAME, TABLE_SCHEMA, TABLE_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME \
       FROM information_schema.KEY_COLUMN_USAGE \
       WHERE REFERENCED_TABLE_NAME = {} AND REFERENCED_TABLE_SCHEMA = DATABASE()",
      sql_literal(table)
    )
  } else {
    format!(
      "SELECT tc.CONSTRAINT_NAME, tc.CONSTRAINT_TYPE, kcu.COLUMN_NAME, kcu.REFERENCED_TABLE_SCHEMA, kcu.REFERENCED_TABLE_NAME, kcu.REFERENCED_COLUMN_NAME \
       FROM information_schema.TABLE_CONSTRAINTS tc \
       LEFT JOIN information_schema.KEY_COLUMN_USAGE kcu \
         ON tc.CONSTRAINT_NAME = kcu.CONSTRAINT_NAME AND tc.TABLE_SCHEMA = kcu.TABLE_SCHEMA AND tc.TABLE_NAME = kcu.TABLE_NAME \
       WHERE tc.TABLE_NAME = {} AND tc.TABLE_SCHEMA = {}",
      sql_literal(table),
      schema
        .map(sql_literal)
        .unwrap_or_else(|| "DATABASE()".into())
    )
  };
  Ok(group_constraint_rows(
    query_rows(conn, &sql).await?,
    inbound,
  ))
}

async fn mysql_ddl<C: Connection + ?Sized>(
  conn: &C,
  schema: Option<&str>,
  table: &str,
) -> anyhow::Result<Option<String>> {
  let target = mysql_table_ref(conn, schema, table);
  let sql = format!("SHOW CREATE TABLE {target}");
  Ok(
    query_rows(conn, &sql)
      .await?
      .into_iter()
      .map(|row| cell(&row, &["Create Table", "Create View", "create table"]))
      .find(|sql| !sql.is_empty()),
  )
}

fn mysql_table_ref<C: Connection + ?Sized>(conn: &C, schema: Option<&str>, table: &str) -> String {
  match schema {
    Some(schema) => format!("{}.{}", conn.quote(schema), conn.quote(table)),
    None => conn.quote_table_ref(table),
  }
}

fn group_constraint_rows(rows: Vec<Map<String, Value>>, inbound: bool) -> Vec<TableRelation> {
  let mut grouped: Vec<TableRelation> = Vec::new();
  for row in rows {
    let name = cell(&row, &["constraint_name", "CONSTRAINT_NAME"]);
    let kind = if inbound {
      "referenced_by".into()
    } else {
      cell(&row, &["constraint_type", "CONSTRAINT_TYPE"]).to_ascii_lowercase()
    };
    let column = cell(&row, &["column_name", "COLUMN_NAME"]);
    let ref_column = cell(
      &row,
      &[
        "ref_column",
        "REFERENCED_COLUMN_NAME",
        "referenced_column_name",
      ],
    );
    let referring = cell(&row, &["table_name", "TABLE_NAME"]);
    if let Some(existing) = grouped.iter_mut().find(|rel| {
      rel.kind == kind
        && rel.name.as_deref() == Some(name.as_str())
        && (!inbound || rel.ref_table.as_deref() == Some(referring.as_str()))
    }) {
      if !column.is_empty() && !existing.columns.contains(&column) {
        existing.columns.push(column);
      }
      if !ref_column.is_empty() && !existing.ref_columns.contains(&ref_column) {
        existing.ref_columns.push(ref_column);
      }
      continue;
    }
    grouped.push(TableRelation {
      kind,
      name: Some(name).filter(|v| !v.is_empty()),
      columns: if column.is_empty() {
        vec![]
      } else {
        vec![column]
      },
      ref_schema: Some(cell(
        &row,
        &[
          "ref_schema",
          "REFERENCED_TABLE_SCHEMA",
          "table_schema",
          "TABLE_SCHEMA",
        ],
      ))
      .filter(|v| !v.is_empty()),
      ref_table: if inbound {
        Some(cell(&row, &["table_name", "TABLE_NAME"])).filter(|v| !v.is_empty())
      } else {
        Some(cell(
          &row,
          &[
            "ref_table",
            "REFERENCED_TABLE_NAME",
            "referenced_table_name",
          ],
        ))
        .filter(|v| !v.is_empty())
      },
      ref_columns: if ref_column.is_empty() {
        vec![]
      } else {
        vec![ref_column]
      },
      ..TableRelation::default()
    });
  }
  grouped
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::dialect::sqlite::SqliteConnection;

  #[tokio::test]
  async fn sqlite_reads_indexes_relations_and_ddl() {
    let path = std::env::temp_dir().join(format!(
      "duckling_meta_{}_{}.db",
      std::process::id(),
      std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
    ));
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn
      .execute_batch(
        "CREATE TABLE parents (id INTEGER PRIMARY KEY, name TEXT);
         CREATE TABLE items (id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES parents(id), name TEXT);
         CREATE INDEX items_name_idx ON items(name);",
      )
      .unwrap();
    drop(conn);

    let db = SqliteConnection {
      path: path.to_string_lossy().to_string(),
    };
    let indexes = table_indexes(&db, None, "items").await.unwrap();
    assert!(indexes.iter().any(|idx| idx.name == "items_name_idx"));
    let relations = table_relations(&db, None, "items").await.unwrap();
    assert!(relations.iter().any(|rel| rel.kind == "primary_key"));
    assert!(relations.iter().any(|rel| rel.kind == "foreign_key"));
    let ddl = table_ddl(&db, None, "items").await.unwrap().unwrap();
    assert!(ddl.to_ascii_uppercase().contains("CREATE TABLE"));
    let referrers = table_referrers(&db, None, "parents").await.unwrap();
    assert!(!referrers.is_empty());
    let _ = std::fs::remove_file(path);
  }
}
