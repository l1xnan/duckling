#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SqlKind {
  Read,
  Write,
  Unknown,
}

pub fn classify_sql(sql: &str) -> SqlKind {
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

pub fn split_statements(sql: &str) -> Vec<String> {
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
  }

  #[test]
  fn splits_statements_respecting_strings() {
    let stmts = split_statements("SELECT ';' as x; SELECT 2;");
    assert_eq!(stmts, vec!["SELECT ';' as x", "SELECT 2"]);
  }
}
