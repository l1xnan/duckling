use sqlparser::ast::{ObjectName, Query, SetExpr, Statement, UtilityOption, ValueWithSpan};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;
use sqlparser::tokenizer::{Location, Token, Tokenizer};

const READ_PRAGMAS: &[&str] = &[
  "table_info",
  "table_xinfo",
  "table_list",
  "index_list",
  "index_info",
  "index_xinfo",
  "database_list",
  "foreign_key_list",
  "foreign_key_check",
  "collation_list",
  "compile_options",
  "function_list",
  "module_list",
  "pragma_list",
  "encoding",
  "integrity_check",
  "quick_check",
  "freelist_count",
  "page_count",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlKind {
  Read,
  Write,
  Unknown,
}

pub fn classify_sql(sql: &str) -> SqlKind {
  let parts = split_statements(sql);
  if parts.is_empty() {
    return SqlKind::Unknown;
  }
  let mut saw_unknown = false;
  for part in &parts {
    match classify_statement_sql(part) {
      SqlKind::Write => return SqlKind::Write,
      SqlKind::Unknown => saw_unknown = true,
      SqlKind::Read => {}
    }
  }
  if saw_unknown {
    SqlKind::Unknown
  } else {
    SqlKind::Read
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
    SqlKind::Unknown => Err(
      "read-only mode only allows SELECT/WITH/SHOW/DESCRIBE/EXPLAIN and read-only PRAGMA statements"
        .into(),
    ),
  }
}

pub fn ensure_single_read_sql(sql: &str) -> Result<(), String> {
  let parts = split_statements(sql);
  if parts.len() != 1 {
    return Err("expected a single read-only SQL statement".into());
  }
  ensure_read_only(&parts[0])
}

pub fn split_statements(sql: &str) -> Vec<String> {
  match split_statements_with_tokenizer(sql) {
    Ok(parts) => parts,
    Err(_) => split_statements_fallback(sql),
  }
}

fn parse_statements(sql: &str) -> Result<Vec<Statement>, sqlparser::parser::ParserError> {
  Parser::parse_sql(&GenericDialect {}, sql)
}

fn classify_statement_sql(sql: &str) -> SqlKind {
  match parse_statements(sql) {
    Ok(statements) if !statements.is_empty() => {
      combine_kinds(statements.iter().map(statement_kind))
    }
    _ => classify_sql_fallback(sql),
  }
}

fn combine_kinds(kinds: impl IntoIterator<Item = SqlKind>) -> SqlKind {
  let mut saw_unknown = false;
  let mut saw_any = false;
  for kind in kinds {
    saw_any = true;
    match kind {
      SqlKind::Write => return SqlKind::Write,
      SqlKind::Unknown => saw_unknown = true,
      SqlKind::Read => {}
    }
  }
  if !saw_any || saw_unknown {
    SqlKind::Unknown
  } else {
    SqlKind::Read
  }
}

fn statement_kind(stmt: &Statement) -> SqlKind {
  match stmt {
    Statement::Query(query) if query_is_read(query) => SqlKind::Read,
    Statement::Query(_) => SqlKind::Write,
    Statement::Explain {
      analyze,
      statement,
      options,
      ..
    } => {
      if *analyze || explain_options_analyze(options) {
        statement_kind(statement)
      } else {
        SqlKind::Read
      }
    }
    Statement::ExplainTable { .. }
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
    | Statement::Fetch { .. } => SqlKind::Read,
    Statement::Pragma { name, value, is_eq } => pragma_kind(name, value.as_ref(), *is_eq),
    _ => SqlKind::Write,
  }
}

fn explain_options_analyze(options: &Option<Vec<UtilityOption>>) -> bool {
  options.as_ref().is_some_and(|opts| {
    opts
      .iter()
      .any(|opt| opt.name.value.eq_ignore_ascii_case("analyze"))
  })
}

fn pragma_kind(name: &ObjectName, value: Option<&ValueWithSpan>, is_eq: bool) -> SqlKind {
  if is_eq {
    return SqlKind::Write;
  }
  if value.is_none() {
    return SqlKind::Read;
  }
  if is_read_pragma(name) {
    SqlKind::Read
  } else {
    SqlKind::Write
  }
}

fn is_read_pragma(name: &ObjectName) -> bool {
  name
    .0
    .last()
    .and_then(|part| part.as_ident())
    .map(|ident| ident.value.to_ascii_lowercase())
    .is_some_and(|pragma| READ_PRAGMAS.contains(&pragma.as_str()))
}

fn query_is_read(query: &Query) -> bool {
  if !query.locks.is_empty() {
    return false;
  }
  if let Some(with) = &query.with
    && !with.cte_tables.iter().all(|cte| query_is_read(&cte.query))
  {
    return false;
  }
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

fn split_statements_with_tokenizer(
  sql: &str,
) -> Result<Vec<String>, sqlparser::tokenizer::TokenizerError> {
  let dialect = GenericDialect {};
  let tokens = Tokenizer::new(&dialect, sql).tokenize_with_location()?;
  let mut parts = Vec::new();
  let mut start = 0usize;
  for token in tokens {
    if token.token == Token::SemiColon {
      let semi = location_to_offset(sql, token.span.start);
      if let Some(part) = sql
        .get(start..semi)
        .map(str::trim)
        .filter(|part| !part.is_empty())
      {
        parts.push(part.to_string());
      }
      start = offset_after_location(sql, token.span.end);
    }
  }
  if start < sql.len()
    && let Some(part) = sql
      .get(start..)
      .map(str::trim)
      .filter(|part| !part.is_empty())
  {
    parts.push(part.to_string());
  }
  Ok(parts)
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

fn offset_after_location(sql: &str, loc: Location) -> usize {
  let start = location_to_offset(sql, loc);
  sql[start..]
    .chars()
    .next()
    .map(|ch| start + ch.len_utf8())
    .unwrap_or(sql.len())
}

fn classify_sql_fallback(sql: &str) -> SqlKind {
  let stripped = strip_sql_noise(sql);
  let first = first_keyword(&stripped);
  match first.as_str() {
    "select" | "show" | "describe" | "desc" | "values" | "table" | "from" => {
      if contains_write_keyword(&stripped) {
        SqlKind::Write
      } else {
        SqlKind::Read
      }
    }
    "with" => {
      if contains_write_keyword(&stripped) {
        SqlKind::Write
      } else {
        SqlKind::Read
      }
    }
    "explain" => classify_explain_fallback(&stripped),
    "pragma" => classify_pragma_fallback(&stripped),
    "insert" | "update" | "delete" | "drop" | "alter" | "create" | "truncate" | "replace"
    | "attach" | "detach" | "copy" | "grant" | "revoke" | "vacuum" | "reindex" | "merge"
    | "call" | "do" | "set" | "use" | "load" | "install" | "comment" | "rename" | "analyze" => {
      SqlKind::Write
    }
    _ => SqlKind::Unknown,
  }
}

fn classify_explain_fallback(stripped: &str) -> SqlKind {
  let keywords = sql_keywords(stripped);
  if keywords.iter().any(|word| word == "analyze") {
    if keywords.iter().any(|word| is_write_keyword(word)) {
      SqlKind::Write
    } else {
      SqlKind::Read
    }
  } else {
    SqlKind::Read
  }
}

fn classify_pragma_fallback(stripped: &str) -> SqlKind {
  if stripped.contains('=') {
    return SqlKind::Write;
  }
  let name = pragma_name(stripped);
  if name.is_empty() {
    return SqlKind::Unknown;
  }
  let has_args = stripped.contains('(');
  if !has_args || READ_PRAGMAS.contains(&name.as_str()) {
    SqlKind::Read
  } else {
    SqlKind::Write
  }
}

fn pragma_name(stripped: &str) -> String {
  let rest = stripped
    .trim()
    .get(6..)
    .unwrap_or("")
    .trim()
    .trim_start_matches(|c: char| c == '.' || c.is_whitespace());
  rest
    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
    .find(|part| !part.is_empty())
    .unwrap_or("")
    .rsplit('.')
    .next()
    .unwrap_or("")
    .to_ascii_lowercase()
}

fn contains_write_keyword(stripped: &str) -> bool {
  sql_keywords(stripped)
    .iter()
    .any(|word| is_write_keyword(word))
}

fn is_write_keyword(word: &str) -> bool {
  matches!(
    word,
    "insert"
      | "update"
      | "delete"
      | "drop"
      | "alter"
      | "create"
      | "truncate"
      | "replace"
      | "merge"
      | "attach"
      | "detach"
      | "copy"
      | "grant"
      | "revoke"
      | "vacuum"
      | "reindex"
      | "call"
  )
}

fn sql_keywords(sql: &str) -> Vec<String> {
  sql
    .split(|c: char| !c.is_ascii_alphabetic())
    .filter(|part| !part.is_empty())
    .map(|part| part.to_ascii_lowercase())
    .collect()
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
    if bytes[i] == b'\'' {
      out.push(' ');
      i += 1;
      while i < bytes.len() {
        if bytes[i] == b'\'' {
          if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
            i += 2;
            continue;
          }
          i += 1;
          break;
        }
        i += 1;
      }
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
    assert!(is_read_only_sql("EXPLAIN DELETE FROM t"));
    assert!(is_read_only_sql("PRAGMA table_info"));
    assert!(is_read_only_sql("PRAGMA table_info(items)"));
    assert!(!is_read_only_sql("INSERT INTO t VALUES (1)"));
    assert!(!is_read_only_sql("DROP TABLE t"));
    assert!(ensure_read_only("DELETE FROM t").is_err());
    assert!(!is_read_only_sql("SELECT 1; DELETE FROM t"));
    assert!(!is_read_only_sql("PRAGMA user_version = 7"));
    assert!(!is_read_only_sql("PRAGMA user_version(7)"));
    assert!(!is_read_only_sql(
      "WITH t AS (DELETE FROM items RETURNING *) SELECT * FROM t"
    ));
    assert!(!is_read_only_sql("EXPLAIN ANALYZE DELETE FROM items"));
    assert!(!is_read_only_sql(
      "EXPLAIN (ANALYZE, BUFFERS) DELETE FROM items"
    ));
    assert!(is_read_only_sql("EXPLAIN ANALYZE SELECT 1"));
    assert!(!is_read_only_sql("ANALYZE items"));
    assert!(!is_read_only_sql("SELECT * FROM items FOR UPDATE"));
  }

  #[test]
  fn splits_statements_respecting_strings() {
    let stmts = split_statements("SELECT ';' as x; SELECT 2;");
    assert_eq!(stmts, vec!["SELECT ';' as x", "SELECT 2"]);
  }

  #[test]
  fn splits_keep_original_ddl_and_utility_sql() {
    assert_eq!(
      split_statements("CREATE TABLE items (id INTEGER, name VARCHAR)"),
      vec!["CREATE TABLE items (id INTEGER, name VARCHAR)"]
    );
    assert_eq!(
      split_statements("ALTER TABLE items ADD COLUMN score REAL"),
      vec!["ALTER TABLE items ADD COLUMN score REAL"]
    );
    assert_eq!(
      split_statements("TRUNCATE TABLE items"),
      vec!["TRUNCATE TABLE items"]
    );
    assert_eq!(
      split_statements("COPY items TO 'x.csv'"),
      vec!["COPY items TO 'x.csv'"]
    );
    assert_eq!(split_statements("ANALYZE items"), vec!["ANALYZE items"]);
    assert_eq!(split_statements("USE db"), vec!["USE db"]);
    assert_eq!(split_statements("CALL foo()"), vec!["CALL foo()"]);
  }

  #[test]
  fn rejects_stacked_browse_sql() {
    assert!(ensure_single_read_sql("SELECT * FROM items WHERE 1=1; DELETE FROM items").is_err());
    assert!(ensure_single_read_sql("SELECT * FROM items WHERE id = 1").is_ok());
  }
}
