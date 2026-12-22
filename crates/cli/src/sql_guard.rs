use sqlparser::ast::{Query, SetExpr, Spanned, Statement};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::Location;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlKind {
  Read,
  Write,
  Unknown,
}

pub fn classify_sql(sql: &str) -> SqlKind {
  match parse_statements(sql) {
    Ok(statements) if !statements.is_empty() => {
      if statements
        .iter()
        .all(|stmt| statement_kind(stmt) == SqlKind::Read)
      {
        SqlKind::Read
      } else if statements
        .iter()
        .any(|stmt| statement_kind(stmt) == SqlKind::Write)
      {
        SqlKind::Write
      } else {
        SqlKind::Unknown
      }
    }
    _ => classify_sql_fallback(sql),
  }
}

pub fn is_read_only_sql(sql: &str) -> bool {
  matches!(classify_sql(sql), SqlKind::Read)
}

pub fn ensure_read_only(sql: &str) -> Result<(), String> {
  match classify_sql(sql) {
    SqlKind::Read => Ok(()),
    SqlKind::Write => {
      Err("read-only mode blocked a write/DDL statement; pass --allow-write to execute it".into())
    }
    SqlKind::Unknown => {
      Err("read-only mode only allows SELECT/WITH/SHOW/DESCRIBE/EXPLAIN/PRAGMA statements".into())
    }
  }
}

pub fn split_statements(sql: &str) -> Vec<String> {
  match parse_statements(sql) {
    Ok(statements) if !statements.is_empty() => statements
      .iter()
      .map(|stmt| statement_sql(sql, stmt))
      .filter(|part| !part.is_empty())
      .collect(),
    _ => split_statements_fallback(sql),
  }
}

fn parse_statements(sql: &str) -> Result<Vec<Statement>, sqlparser::parser::ParserError> {
  Parser::parse_sql(&GenericDialect {}, sql)
}

fn statement_kind(stmt: &Statement) -> SqlKind {
  match stmt {
    Statement::Query(query) if query_is_read(query) => SqlKind::Read,
    Statement::Explain { .. }
    | Statement::ExplainTable { .. }
    | Statement::ShowFunctions { .. }
    | Statement::ShowVariable { .. }
    | Statement::ShowStatus { .. }
    | Statement::ShowVariables { .. }
    | Statement::ShowCreate { .. }
    | Statement::ShowColumns { .. }
    | Statement::ShowCatalogs { .. }
    | Statement::ShowDatabases { .. }
    | Statement::ShowProcessList { .. }
    | Statement::ShowSchemas { .. }
    | Statement::ShowCharset(_)
    | Statement::ShowObjects(_)
    | Statement::ShowTables { .. }
    | Statement::ShowViews { .. }
    | Statement::ShowCollation { .. }
    | Statement::Pragma { .. }
    | Statement::Analyze(_)
    | Statement::Fetch { .. } => SqlKind::Read,
    Statement::Query(_) => SqlKind::Write,
    _ => SqlKind::Write,
  }
}

fn query_is_read(query: &Query) -> bool {
  set_expr_is_read(&query.body)
}

fn set_expr_is_read(expr: &SetExpr) -> bool {
  match expr {
    SetExpr::Select(select) => select.into.is_none(),
    SetExpr::Query(query) => query_is_read(query),
    SetExpr::SetOperation { left, right, .. } => set_expr_is_read(left) && set_expr_is_read(right),
    SetExpr::Values(_) | SetExpr::Table(_) => true,
    SetExpr::Insert(_) | SetExpr::Update(_) | SetExpr::Delete(_) | SetExpr::Merge(_) => false,
  }
}

fn statement_sql(sql: &str, stmt: &Statement) -> String {
  let span = stmt.span();
  if span.start.line == 0 || span.end.line == 0 {
    return stmt.to_string();
  }
  let start = location_to_offset(sql, span.start);
  let end = location_to_offset(sql, span.end).min(sql.len());
  if start >= end || end > sql.len() {
    return stmt.to_string();
  }
  sql[start..end]
    .trim()
    .trim_end_matches(';')
    .trim()
    .to_string()
}

fn location_to_offset(sql: &str, loc: Location) -> usize {
  let mut line = 1u64;
  let mut column = 1u64;
  for (idx, ch) in sql.char_indices() {
    if line == loc.line && column == loc.column {
      return idx;
    }
    if ch == '\n' {
      line += 1;
      column = 1;
    } else {
      column += 1;
    }
  }
  sql.len()
}

fn classify_sql_fallback(sql: &str) -> SqlKind {
  let stripped = strip_sql_noise(sql);
  let first = first_keyword(&stripped);
  match first.as_str() {
    "select" | "with" | "show" | "describe" | "desc" | "explain" | "pragma" | "values"
    | "table" | "from" => SqlKind::Read,
    "insert" | "update" | "delete" | "drop" | "alter" | "create" | "truncate" | "replace"
    | "attach" | "detach" | "copy" | "grant" | "revoke" | "vacuum" | "reindex" | "merge"
    | "call" | "do" | "set" | "use" | "load" | "install" | "comment" | "rename" => SqlKind::Write,
    _ => SqlKind::Unknown,
  }
}

fn strip_sql_noise(sql: &str) -> String {
  let mut out = String::with_capacity(sql.len());
  let bytes = sql.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
      i += 2;
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }
    if bytes[i] == b'#' {
      i += 1;
      while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }
    if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
      i += 2;
      while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
        i += 1;
      }
      i = (i + 2).min(bytes.len());
      continue;
    }
    out.push(bytes[i] as char);
    i += 1;
  }
  out
}

fn first_keyword(sql: &str) -> String {
  sql
    .split(|c: char| !c.is_ascii_alphabetic())
    .find(|part| !part.is_empty())
    .unwrap_or("")
    .to_ascii_lowercase()
}

fn split_statements_fallback(sql: &str) -> Vec<String> {
  let mut stmts = Vec::new();
  let mut current = String::new();
  let mut chars = sql.chars().peekable();
  let mut in_single = false;
  let mut in_double = false;
  while let Some(c) = chars.next() {
    if c == '\'' && !in_double {
      in_single = !in_single;
      current.push(c);
      continue;
    }
    if c == '"' && !in_single {
      in_double = !in_double;
      current.push(c);
      continue;
    }
    if c == ';' && !in_single && !in_double {
      let trimmed = current.trim();
      if !trimmed.is_empty() {
        stmts.push(trimmed.to_string());
      }
      current.clear();
      continue;
    }
    current.push(c);
  }
  let trimmed = current.trim();
  if !trimmed.is_empty() {
    stmts.push(trimmed.to_string());
  }
  stmts
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn classifies_read_and_write() {
    assert!(is_read_only_sql("SELECT 1"));
    assert!(is_read_only_sql(
      "/* c */ WITH t AS (SELECT 1) SELECT * FROM t"
    ));
    assert!(is_read_only_sql("-- hi\nEXPLAIN SELECT 1"));
    assert!(!is_read_only_sql("INSERT INTO t VALUES (1)"));
    assert!(!is_read_only_sql("DROP TABLE t"));
    assert!(ensure_read_only("DELETE FROM t").is_err());
    assert!(!is_read_only_sql("SELECT 1; DELETE FROM t"));
  }

  #[test]
  fn splits_statements_respecting_strings() {
    let stmts = split_statements("SELECT ';' as x; SELECT 2;");
    assert_eq!(stmts, vec!["SELECT ';' as x", "SELECT 2"]);
  }
}
