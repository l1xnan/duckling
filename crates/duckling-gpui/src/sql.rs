use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlStatementSlice {
  pub start: usize,
  pub end: usize,
  pub text: String,
}

pub fn split_sql_by_semicolon(sql: &str) -> Vec<SqlStatementSlice> {
  let bytes = sql.as_bytes();
  let mut ranges = Vec::new();
  let mut stmt_start = 0usize;
  let mut i = 0usize;
  let mut state = Lex::Normal;
  let mut dollar_close: Option<String> = None;

  while i < bytes.len() {
    let c = bytes[i] as char;
    let next = bytes.get(i + 1).copied().map(|b| b as char);
    match state {
      Lex::Normal => {
        if c == '-' && next == Some('-') {
          state = Lex::LineComment;
          i += 2;
          continue;
        }
        if c == '#' {
          state = Lex::LineComment;
          i += 1;
          continue;
        }
        if c == '/' && next == Some('*') {
          state = Lex::BlockComment;
          i += 2;
          continue;
        }
        if c == '\'' {
          state = Lex::Single;
          i += 1;
          continue;
        }
        if c == '"' {
          state = Lex::Double;
          i += 1;
          continue;
        }
        if c == '`' {
          state = Lex::Backtick;
          i += 1;
          continue;
        }
        if c == '$' {
          if let Some((tag, next_i)) = read_dollar_tag(sql, i) {
            dollar_close = Some(tag);
            state = Lex::Dollar;
            i = next_i;
            continue;
          }
        }
        if c == ';' {
          ranges.push((stmt_start, i + 1));
          stmt_start = i + 1;
          i += 1;
          continue;
        }
        i += 1;
      }
      Lex::LineComment => {
        if c == '\n' {
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::BlockComment => {
        if c == '*' && next == Some('/') {
          state = Lex::Normal;
          i += 2;
          continue;
        }
        i += 1;
      }
      Lex::Single => {
        if c == '\'' {
          if next == Some('\'') {
            i += 2;
            continue;
          }
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::Double => {
        if c == '"' {
          if next == Some('"') {
            i += 2;
            continue;
          }
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::Backtick => {
        if c == '`' {
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::Dollar => {
        if let Some(tag) = dollar_close.as_ref() {
          if sql_starts_with_at(sql, i, tag) {
            i += tag.len();
            state = Lex::Normal;
            dollar_close = None;
            continue;
          }
        }
        i += 1;
      }
    }
  }
  if stmt_start < sql.len() {
    ranges.push((stmt_start, sql.len()));
  }
  ranges
    .into_iter()
    .filter_map(|(start, end)| {
      let text = sql[start..end]
        .trim()
        .trim_end_matches(';')
        .trim()
        .to_string();
      if text.is_empty() {
        None
      } else {
        Some(SqlStatementSlice { start, end, text })
      }
    })
    .collect()
}

pub fn statement_at_offset(sql: &str, offset: usize) -> Option<SqlStatementSlice> {
  let slices = split_sql_by_semicolon(sql);
  if slices.is_empty() {
    let text = sql.trim().to_string();
    if text.is_empty() {
      return None;
    }
    return Some(SqlStatementSlice {
      start: 0,
      end: sql.len(),
      text,
    });
  }
  slices
    .iter()
    .find(|s| offset >= s.start && offset <= s.end)
    .cloned()
    .or_else(|| slices.last().cloned())
}

pub fn sql_to_run(sql: &str, selected: Option<&str>, offset: usize, split: bool) -> String {
  if let Some(sel) = selected.map(str::trim).filter(|s| !s.is_empty()) {
    return sel.to_string();
  }
  if split {
    if let Some(stmt) = statement_at_offset(sql, offset) {
      return stmt.text;
    }
  }
  sql.trim().to_string()
}

pub fn is_mysql_family(dialect: &str) -> bool {
  matches!(dialect.to_ascii_lowercase().as_str(), "mysql" | "mariadb" | "tidb")
}

pub fn is_postgres_family(dialect: &str) -> bool {
  matches!(dialect.to_ascii_lowercase().as_str(), "postgres" | "cockroachdb")
}

pub fn build_explain_sql(source_sql: &str, dialect: &str, analyze: bool) -> String {
  let inner = source_sql.trim().trim_end_matches(';').trim();
  let d = dialect.to_lowercase();
  if is_mysql_family(&d) {
    return if analyze {
      format!("EXPLAIN ANALYZE {inner}")
    } else {
      format!("EXPLAIN {inner}")
    };
  }
  if is_postgres_family(&d) || d == "duckdb" {
    return if analyze {
      format!("EXPLAIN (ANALYZE, BUFFERS) {inner}")
    } else {
      format!("EXPLAIN {inner}")
    };
  }
  format!("EXPLAIN {inner}")
}

pub(crate) fn flatten_sql(sql: &str) -> String {
  sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn sql_preview(sql: &str, max_chars: usize) -> String {
  let flat = flatten_sql(sql);
  if flat.is_empty() {
    return String::new();
  }
  let mut preview: String = flat.chars().take(max_chars).collect();
  if flat.chars().count() > max_chars {
    preview.push('…');
  }
  preview
}

pub fn quote_ident(name: &str) -> String {
  if name
    .chars()
    .all(|c| c.is_ascii_alphanumeric() || c == '_')
    && name
      .chars()
      .next()
      .map(|c| c.is_ascii_alphabetic() || c == '_')
      .unwrap_or(false)
  {
    name.to_string()
  } else {
    format!("\"{}\"", name.replace('"', "\"\""))
  }
}

pub fn quote_ident_for(name: &str, dialect: &str) -> String {
  let d = dialect.to_lowercase();
  let q = if matches!(d.as_str(), "mysql" | "mariadb" | "tidb" | "clickhouse") {
    '`'
  } else {
    '"'
  };
  format!("{q}{}{q}", name.replace(q, &format!("{q}{q}")))
}

fn is_sql_expression(table_expr: &str) -> bool {
  let t = table_expr.trim();
  if t.starts_with('(') {
    return true;
  }
  let Some(open) = t.find('(') else {
    return false;
  };
  let name = t[..open].to_ascii_lowercase();
  t.ends_with(')') && name.starts_with("read_")
}

pub fn quote_table_expr(table_expr: &str, dialect: &str) -> String {
  let t = table_expr.trim();
  if is_sql_expression(t) {
    return t.to_string();
  }
  let parts: Vec<&str> = t.split('.').filter(|part| !part.is_empty()).collect();
  let relation = if is_postgres_family(dialect) && parts.len() >= 3 {
    &parts[1..]
  } else {
    parts.as_slice()
  };
  relation
    .iter()
    .map(|part| quote_ident_for(part, dialect))
    .collect::<Vec<_>>()
    .join(".")
}

pub fn pg_schema_and_table(qualified: &str) -> (String, String) {
  let parts: Vec<&str> = qualified
    .split('.')
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect();
  if parts.len() >= 3 {
    (
      parts[parts.len() - 2].to_string(),
      parts[parts.len() - 1].to_string(),
    )
  } else if parts.len() == 2 {
    (parts[0].to_string(), parts[1].to_string())
  } else {
    (
      "public".into(),
      parts.first().copied().unwrap_or(qualified).to_string(),
    )
  }
}

pub fn sample_sql(table_expr: &str, dialect: &str, limit: usize) -> String {
  let dialect = dialect.to_lowercase();
  let from = quote_table_expr(table_expr, &dialect);
  if is_postgres_family(&dialect) {
    format!("SELECT * FROM {from} TABLESAMPLE SYSTEM (1) LIMIT {limit}")
  } else if dialect == "duckdb" {
    format!("SELECT * FROM {from} USING SAMPLE {limit} ROWS")
  } else if dialect == "clickhouse" {
    format!("SELECT * FROM {from} SAMPLE 0.01 LIMIT {limit}")
  } else if is_mysql_family(&dialect) {
    format!("SELECT * FROM {from} ORDER BY RAND() LIMIT {limit}")
  } else {
    format!("SELECT * FROM {from} ORDER BY RANDOM() LIMIT {limit}")
  }
}

pub fn describe_sql(table_expr: &str, dialect: &str) -> String {
  let d = dialect.to_lowercase();
  let t = quote_table_expr(table_expr, &d);
  if is_mysql_family(&d) {
    format!("DESCRIBE {t}")
  } else if is_postgres_family(&d) {
    let (schema, table) = pg_schema_and_table(table_expr);
    format!(
      "SELECT column_name, data_type, is_nullable, column_default FROM information_schema.columns WHERE table_schema = '{}' AND table_name = '{}' ORDER BY ordinal_position",
      schema.replace('\'', "''"),
      table.replace('\'', "''")
    )
  } else if d == "sqlite" {
    format!("PRAGMA table_info({t})")
  } else if d == "duckdb" {
    format!("DESCRIBE SELECT * FROM {t} LIMIT 0")
  } else if d == "clickhouse" {
    format!("DESCRIBE TABLE {t}")
  } else {
    format!("SELECT * FROM {t} WHERE 1=0")
  }
}

pub fn show_columns_sql(table_expr: &str, dialect: &str) -> String {
  let d = dialect.to_lowercase();
  if d == "sqlite" {
    let table = table_expr
      .rsplit('.')
      .next()
      .unwrap_or(table_expr)
      .replace('\'', "''");
    format!("SELECT * FROM pragma_table_info('{table}')")
  } else {
    describe_sql(table_expr, dialect)
  }
}

fn sql_literal(value: &str) -> String {
  value.replace('\'', "''")
}

pub fn selected_schema_name(schema: &str) -> String {
  let mut name = schema.trim();
  if let Some(stripped) = name.strip_suffix("-tables").or_else(|| name.strip_suffix("-views")) {
    name = stripped;
  }
  name.trim_matches('.').to_string()
}

pub fn show_schema_sql(schema: &str, dialect: &str) -> String {
  let d = dialect.to_lowercase();
  let selected = selected_schema_name(schema);
  if d == "sqlite" {
    if selected.is_empty() || selected.eq_ignore_ascii_case("main") {
      "SELECT * FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT IN ('sqlite_sequence', 'sqlite_stat1')".into()
    } else {
      format!(
        "SELECT * FROM {}.sqlite_master WHERE type IN ('table', 'view') AND name NOT IN ('sqlite_sequence', 'sqlite_stat1')",
        quote_ident_for(&selected, "sqlite")
      )
    }
  } else if is_mysql_family(&d) {
    if selected.is_empty() {
      "SHOW FULL TABLES".into()
    } else {
      format!(
        "SELECT table_schema, table_name, table_type FROM information_schema.tables WHERE table_schema = '{}' ORDER BY table_type, table_name",
        sql_literal(&selected)
      )
    }
  } else if is_postgres_family(&d) {
    let schema = if selected.is_empty() {
      "public".to_string()
    } else if let Some((_, schema)) = selected.split_once('.') {
      schema.to_string()
    } else {
      selected
    };
    format!(
      "SELECT table_schema, table_name, table_type FROM information_schema.tables WHERE table_schema = '{}' ORDER BY table_name",
      sql_literal(&schema)
    )
  } else if d == "clickhouse" {
    if selected.is_empty() {
      "SHOW TABLES".into()
    } else {
      format!(
        "SELECT database, name, engine FROM system.tables WHERE database = '{}' ORDER BY name",
        sql_literal(&selected)
      )
    }
  } else if d == "duckdb" {
    if selected.is_empty() {
      "SELECT table_catalog, table_schema, table_name, table_type FROM information_schema.tables ORDER BY table_catalog, table_schema, table_name".into()
    } else if let Some((catalog, schema)) = selected.split_once('.') {
      format!(
        "SELECT table_catalog, table_schema, table_name, table_type FROM information_schema.tables WHERE table_catalog = '{}' AND table_schema = '{}' ORDER BY table_name",
        sql_literal(catalog),
        sql_literal(schema)
      )
    } else {
      format!(
        "SELECT table_catalog, table_schema, table_name, table_type FROM information_schema.tables WHERE table_catalog = '{0}' OR table_schema = '{0}' ORDER BY table_schema, table_name",
        sql_literal(&selected)
      )
    }
  } else {
    "SHOW TABLES".into()
  }
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn drop_table_sql(table_expr: &str, dialect: &str) -> String {
  format!("DROP TABLE {}", quote_table_expr(table_expr, dialect))
}

pub fn strip_trailing_semicolons(sql: &str) -> String {
  sql.trim().trim_end_matches(';').trim().to_string()
}

pub fn normalize_select_extras(extras: Option<&str>) -> Option<String> {
  let extras = extras.map(str::trim).filter(|s| !s.is_empty())?;
  if extras.starts_with(',') {
    Some(extras.to_string())
  } else {
    Some(format!(", {extras}"))
  }
}

pub fn wrap_sql_result(
  sql: &str,
  extras: Option<&str>,
  where_sql: Option<&str>,
  order_by: Option<&str>,
) -> String {
  let inner = strip_trailing_semicolons(sql);
  let extras = normalize_select_extras(extras);
  let where_sql = where_sql.map(str::trim).filter(|s| !s.is_empty());
  let order_by = order_by.map(str::trim).filter(|s| !s.is_empty());
  if extras.is_none() && where_sql.is_none() && order_by.is_none() {
    return inner;
  }
  let select = match extras {
    Some(extras) => format!("*{extras}"),
    None => "*".into(),
  };
  let mut out = format!("SELECT {select} FROM (\n{inner}\n) AS __duckling_src");
  if let Some(where_sql) = where_sql {
    out.push_str(" WHERE ");
    out.push_str(where_sql);
  }
  if let Some(order_by) = order_by {
    out.push_str(" ORDER BY ");
    out.push_str(order_by);
  }
  out
}

fn clamp_char_boundary(sql: &str, mut offset: usize) -> usize {
  offset = offset.min(sql.len());
  while offset > 0 && !sql.is_char_boundary(offset) {
    offset -= 1;
  }
  offset
}

fn sql_starts_with_at(sql: &str, i: usize, tag: &str) -> bool {
  sql.get(i..).is_some_and(|rest| rest.starts_with(tag))
}

pub fn prefix_at(sql: &str, offset: usize) -> (usize, String) {
  let offset = clamp_char_boundary(sql, offset);
  let mut start = offset;
  while start > 0 {
    let Some(prev) = sql[..start].chars().next_back() else {
      break;
    };
    if prev.is_ascii_alphanumeric() || prev == '_' || prev == '.' {
      start -= prev.len_utf8();
    } else {
      break;
    }
  }
  (start, sql[start..offset].to_string())
}

pub fn completion_candidates(
  sql: &str,
  offset: usize,
  tables: &[(String, Vec<String>)],
  functions: &[String],
) -> Vec<String> {
  let (_, prefix) = prefix_at(sql, offset);
  let lower = prefix.to_lowercase();
  let mut out = Vec::new();
  const KEYWORDS: &[&str] = &[
    "SELECT", "FROM", "WHERE", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "ON", "GROUP", "BY",
    "ORDER", "LIMIT", "OFFSET", "HAVING", "WITH", "AS", "AND", "OR", "NOT", "IN", "IS", "NULL",
    "INSERT", "UPDATE", "DELETE", "CREATE", "DROP", "EXPLAIN", "UNION", "ALL", "DISTINCT", "CASE",
    "WHEN", "THEN", "ELSE", "END", "BETWEEN", "LIKE", "ASC", "DESC",
  ];
  for kw in KEYWORDS {
    if lower.is_empty() || kw.to_lowercase().starts_with(&lower) {
      out.push((*kw).to_string());
    }
  }
  if let Some((qual, rest)) = prefix.rsplit_once('.') {
    let qual_l = qual.to_lowercase();
    for (table, cols) in tables {
      if table.to_lowercase() == qual_l || table.to_lowercase().ends_with(&format!(".{qual_l}")) {
        for col in cols {
          if rest.is_empty() || col.to_lowercase().starts_with(&rest.to_lowercase()) {
            out.push(col.clone());
          }
        }
      }
    }
  } else {
    for (table, cols) in tables {
      if lower.is_empty() || table.to_lowercase().contains(&lower) {
        out.push(table.clone());
      }
      for col in cols {
        if lower.is_empty() || col.to_lowercase().starts_with(&lower) {
          out.push(col.clone());
        }
      }
    }
  }
  for f in functions {
    if lower.is_empty() || f.to_lowercase().starts_with(&lower) {
      out.push(f.clone());
    }
  }
  out.sort();
  out.dedup();
  out.truncate(80);
  out
}

fn format_yaml_scalar(value: &str) -> String {
  if value.is_empty()
    || value.chars().any(|c| {
      c.is_whitespace() || matches!(c, ':' | '#' | '{' | '}' | '[' | ']' | ',' | '&' | '*' | '?' | '|' | '>' | '!' | '%' | '@' | '`' | '\'' | '"')
    })
  {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
  } else {
    value.to_string()
  }
}

pub fn format_vars_block(values: &BTreeMap<String, Vec<String>>, key_order: &[String]) -> String {
  let mut keys: Vec<String> = key_order.to_vec();
  for key in values.keys() {
    if !keys.iter().any(|existing| existing == key) {
      keys.push(key.clone());
    }
  }
  let mut lines = vec!["/*".to_string(), "@vars".to_string()];
  for key in keys {
    let list = values.get(&key).cloned().unwrap_or_default();
    if list.len() <= 1 {
      lines.push(format!("{key}: {}", format_yaml_scalar(list.first().map(String::as_str).unwrap_or(""))));
    } else {
      lines.push(format!("{key}:"));
      for item in list {
        lines.push(format!("  - {}", format_yaml_scalar(&item)));
      }
    }
  }
  lines.push("*/".to_string());
  lines.join("\n")
}

pub fn apply_vars_to_sql(
  template_body: &str,
  values: &BTreeMap<String, Vec<String>>,
  key_order: &[String],
) -> String {
  let body = template_body.trim_start();
  let block = format_vars_block(values, key_order);
  if body.is_empty() {
    block
  } else {
    format!("{block}\n\n{body}")
  }
}

pub fn merge_macro_values(
  provided: &BTreeMap<String, Vec<String>>,
  filled: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
  let mut out = provided.clone();
  for (key, values) in filled {
    if !values.is_empty() {
      out.insert(key.clone(), values.clone());
    }
  }
  out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CtePreview {
  pub sql: String,
  pub cte_name: String,
}

fn is_ident_start(c: char) -> bool {
  c == '_' || c.is_ascii_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
  c == '_' || c.is_ascii_alphanumeric()
}

fn skip_ws_and_comments(sql: &str, mut i: usize) -> usize {
  let bytes = sql.as_bytes();
  while i < bytes.len() {
    let c = bytes[i] as char;
    let next = bytes.get(i + 1).copied().map(|b| b as char);
    if c.is_whitespace() {
      i += 1;
      continue;
    }
    if c == '-' && next == Some('-') {
      i += 2;
      while i < bytes.len() && bytes[i] as char != '\n' {
        i += 1;
      }
      continue;
    }
    if c == '/' && next == Some('*') {
      i += 2;
      while i + 1 < bytes.len() && !(bytes[i] as char == '*' && bytes[i + 1] as char == '/') {
        i += 1;
      }
      i = (i + 2).min(bytes.len());
      continue;
    }
    break;
  }
  i
}

fn read_sql_ident(sql: &str, i: usize) -> Option<(String, usize)> {
  let bytes = sql.as_bytes();
  if i >= bytes.len() {
    return None;
  }
  let c = bytes[i] as char;
  if c == '"' || c == '`' {
    let quote = c;
    let mut j = i + 1;
    let mut name = String::new();
    while j < bytes.len() {
      let ch = bytes[j] as char;
      if ch == quote {
        if bytes.get(j + 1).copied().map(|b| b as char) == Some(quote) {
          name.push(quote);
          j += 2;
          continue;
        }
        return Some((name, j + 1));
      }
      name.push(ch);
      j += 1;
    }
    return None;
  }
  if !is_ident_start(c) {
    return None;
  }
  let mut j = i + 1;
  while j < bytes.len() && is_ident_continue(bytes[j] as char) {
    j += 1;
  }
  Some((sql[i..j].to_string(), j))
}

fn ident_key(name: &str) -> String {
  name.to_ascii_lowercase()
}

fn identifier_at(sql: &str, offset: usize) -> Option<String> {
  let clamped = clamp_char_boundary(sql, offset);
  let try_at = |idx: usize| -> Option<String> {
    if idx > sql.len() || !sql.is_char_boundary(idx) {
      return None;
    }
    let mut start = idx;
    while start > 0 {
      let prev = sql[..start].chars().next_back()?;
      if is_ident_continue(prev) || prev == '"' || prev == '`' {
        start -= prev.len_utf8();
      } else {
        break;
      }
    }
    let (name, end) = read_sql_ident(sql, start)?;
    if idx >= start && idx <= end {
      Some(name)
    } else {
      None
    }
  };
  try_at(clamped).or_else(|| {
    if clamped == 0 {
      None
    } else {
      try_at(clamp_char_boundary(sql, clamped - 1))
    }
  })
}

fn skip_balanced_parens(sql: &str, mut i: usize) -> Option<usize> {
  let bytes = sql.as_bytes();
  if bytes.get(i).copied().map(|b| b as char) != Some('(') {
    return None;
  }
  let mut depth = 0i32;
  let mut state = Lex::Normal;
  let mut dollar_close: Option<String> = None;
  while i < bytes.len() {
    let c = bytes[i] as char;
    let next = bytes.get(i + 1).copied().map(|b| b as char);
    match state {
      Lex::Normal => {
        if c == '-' && next == Some('-') {
          state = Lex::LineComment;
          i += 2;
          continue;
        }
        if c == '/' && next == Some('*') {
          state = Lex::BlockComment;
          i += 2;
          continue;
        }
        if c == '\'' {
          state = Lex::Single;
          i += 1;
          continue;
        }
        if c == '"' {
          state = Lex::Double;
          i += 1;
          continue;
        }
        if c == '`' {
          state = Lex::Backtick;
          i += 1;
          continue;
        }
        if c == '$' {
          if let Some((tag, next_i)) = read_dollar_tag(sql, i) {
            dollar_close = Some(tag);
            state = Lex::Dollar;
            i = next_i;
            continue;
          }
        }
        if c == '(' {
          depth += 1;
        } else if c == ')' {
          depth -= 1;
          if depth == 0 {
            return Some(i + 1);
          }
        }
        i += 1;
      }
      Lex::LineComment => {
        if c == '\n' {
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::BlockComment => {
        if c == '*' && next == Some('/') {
          state = Lex::Normal;
          i += 2;
          continue;
        }
        i += 1;
      }
      Lex::Single => {
        if c == '\'' {
          if next == Some('\'') {
            i += 2;
            continue;
          }
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::Double => {
        if c == '"' {
          if next == Some('"') {
            i += 2;
            continue;
          }
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::Backtick => {
        if c == '`' {
          state = Lex::Normal;
        }
        i += 1;
      }
      Lex::Dollar => {
        if let Some(tag) = dollar_close.as_ref() {
          if sql_starts_with_at(sql, i, tag) {
            i += tag.len();
            state = Lex::Normal;
            dollar_close = None;
            continue;
          }
        }
        i += 1;
      }
    }
  }
  None
}

fn parse_with_ctes(sql: &str) -> Option<(usize, Vec<(String, usize)>)> {
  let mut i = skip_ws_and_comments(sql, 0);
  let (kw, next) = read_sql_ident(sql, i)?;
  if !kw.eq_ignore_ascii_case("WITH") {
    return None;
  }
  let with_start = i;
  i = skip_ws_and_comments(sql, next);
  if let Some((maybe_recursive, after)) = read_sql_ident(sql, i) {
    if maybe_recursive.eq_ignore_ascii_case("RECURSIVE") {
      i = skip_ws_and_comments(sql, after);
    }
  }
  let mut ctes = Vec::new();
  loop {
    let (name, after_name) = read_sql_ident(sql, i)?;
    i = skip_ws_and_comments(sql, after_name);
    if sql.as_bytes().get(i).copied().map(|b| b as char) == Some('(') {
      i = skip_balanced_parens(sql, i)?;
      i = skip_ws_and_comments(sql, i);
    }
    let (as_kw, after_as) = read_sql_ident(sql, i)?;
    if !as_kw.eq_ignore_ascii_case("AS") {
      return None;
    }
    i = skip_ws_and_comments(sql, after_as);
    if let Some((maybe_mat, after_mat)) = read_sql_ident(sql, i) {
      if maybe_mat.eq_ignore_ascii_case("NOT") {
        i = skip_ws_and_comments(sql, after_mat);
        let (mat, after_mat2) = read_sql_ident(sql, i)?;
        if !mat.eq_ignore_ascii_case("MATERIALIZED") {
          return None;
        }
        i = skip_ws_and_comments(sql, after_mat2);
      } else if maybe_mat.eq_ignore_ascii_case("MATERIALIZED") {
        i = skip_ws_and_comments(sql, after_mat);
      }
    }
    let end = skip_balanced_parens(sql, i)?;
    ctes.push((name, end));
    i = skip_ws_and_comments(sql, end);
    if sql.as_bytes().get(i).copied().map(|b| b as char) == Some(',') {
      i = skip_ws_and_comments(sql, i + 1);
      continue;
    }
    break;
  }
  if ctes.is_empty() {
    None
  } else {
    Some((with_start, ctes))
  }
}

pub fn resolve_cte_preview(
  sql: &str,
  offset: usize,
  selected: Option<&str>,
  dialect: &str,
) -> Option<CtePreview> {
  let (with_start, ctes) = parse_with_ctes(sql)?;
  let candidate = if let Some(sel) = selected.map(str::trim).filter(|s| !s.is_empty()) {
    if sel.contains(|c: char| c.is_whitespace() || c == ',') {
      return None;
    }
    sel.trim_matches(|c| c == '"' || c == '`').to_string()
  } else {
    identifier_at(sql, offset).or_else(|| {
      let names = extract_cte_names(sql);
      if names.len() == 1 {
        names.into_iter().next()
      } else {
        None
      }
    })?
  };
  let hit = ctes.iter().find(|(name, _)| ident_key(name) == ident_key(&candidate))?;
  let head = sql[with_start..hit.1].trim_end();
  Some(CtePreview {
    sql: format!("{head}\nSELECT * FROM {}", quote_ident_for(&hit.0, dialect)),
    cte_name: hit.0.clone(),
  })
}

pub fn extract_cte_names(sql: &str) -> Vec<String> {
  let upper = sql.to_uppercase();
  if !upper.trim_start().starts_with("WITH") {
    return Vec::new();
  }
  let mut names = Vec::new();
  let rest = sql.trim_start();
  let rest = rest.get(4..).unwrap_or("").trim_start();
  let rest = if rest.to_uppercase().starts_with("RECURSIVE") {
    rest[9..].trim_start()
  } else {
    rest
  };
  for part in rest.split(',') {
    let name = part
      .trim()
      .split(|c: char| c.is_whitespace() || c == '(')
      .next()
      .unwrap_or("")
      .trim_matches('"');
    if !name.is_empty() && name.to_uppercase() != "SELECT" {
      names.push(name.to_string());
    } else {
      break;
    }
  }
  names
}

#[derive(Clone, Copy)]
enum Lex {
  Normal,
  Single,
  Double,
  Backtick,
  LineComment,
  BlockComment,
  Dollar,
}

fn read_dollar_tag(sql: &str, i: usize) -> Option<(String, usize)> {
  if sql.as_bytes().get(i).copied()? != b'$' {
    return None;
  }
  let rest = &sql[i + 1..];
  let close = rest.find('$')?;
  let tag = format!("${}$", &rest[..close]);
  Some((tag, i + 1 + close + 1))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn split_respects_strings_and_comments() {
    let sql = "select ';' as a; -- comment;\nselect 2;";
    let parts = split_sql_by_semicolon(sql);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].text, "select ';' as a");
    assert!(parts[1].text.contains("select 2"));
    assert!(!parts[1].text.contains("select ';'"));
  }

  #[test]
  fn split_keeps_non_ascii_inside_dollar_quotes() {
    let untagged = split_sql_by_semicolon("SELECT $$你好$$; SELECT 2;");
    assert_eq!(untagged.len(), 2);
    assert_eq!(untagged[0].text, "SELECT $$你好$$");
    assert_eq!(untagged[1].text, "SELECT 2");

    let tagged = split_sql_by_semicolon("SELECT $tag$中文$tag$; SELECT 2;");
    assert_eq!(tagged.len(), 2);
    assert_eq!(tagged[0].text, "SELECT $tag$中文$tag$");
    assert_eq!(tagged[1].text, "SELECT 2");
  }

  #[test]
  fn prefix_and_identifier_clamp_utf8_offsets() {
    let sql = "select 你好";
    let mid = sql.find('你').unwrap() + 1;
    assert!(!sql.is_char_boundary(mid));
    let (start, prefix) = prefix_at(sql, mid);
    assert!(sql.is_char_boundary(start));
    assert_eq!(prefix, "");
    let (_, ascii_prefix) = prefix_at("select amount", 9);
    assert_eq!(ascii_prefix, "am");
    let mixed = "select 你好 from t";
    let mid_cjk = mixed.find('你').unwrap() + 1;
    assert!(!mixed.is_char_boundary(mid_cjk));
    let _ = identifier_at(mixed, mid_cjk);
    let ident_sql = "select item_id";
    assert_eq!(identifier_at(ident_sql, ident_sql.len()).as_deref(), Some("item_id"));
  }

  #[test]
  fn explain_mysql_and_duckdb() {
    assert_eq!(build_explain_sql("select 1;", "mysql", false), "EXPLAIN select 1");
    assert_eq!(
      build_explain_sql("select 1", "duckdb", true),
      "EXPLAIN (ANALYZE, BUFFERS) select 1"
    );
  }

  #[test]
  fn completion_includes_table_and_column() {
    let tables = vec![("orders".into(), vec!["id".into(), "amount".into()])];
    let items = completion_candidates("select am", 9, &tables, &["count".into()]);
    assert!(items.iter().any(|s| s == "amount"));
  }

  #[test]
  fn explorer_sql_quotes_table_by_dialect() {
    assert_eq!(
      sample_sql("items", "sqlite", 100),
      "SELECT * FROM \"items\" ORDER BY RANDOM() LIMIT 100"
    );
    assert_eq!(
      sample_sql("items", "mysql", 100),
      "SELECT * FROM `items` ORDER BY RAND() LIMIT 100"
    );
    assert_eq!(
      sample_sql("items", "postgres", 100),
      "SELECT * FROM \"items\" TABLESAMPLE SYSTEM (1) LIMIT 100"
    );
    assert_eq!(
      sample_sql("items", "cockroachdb", 100),
      "SELECT * FROM \"items\" TABLESAMPLE SYSTEM (1) LIMIT 100"
    );
    assert_eq!(
      sample_sql("items", "mariadb", 100),
      "SELECT * FROM `items` ORDER BY RAND() LIMIT 100"
    );
    assert_eq!(
      sample_sql("items", "tidb", 100),
      "SELECT * FROM `items` ORDER BY RAND() LIMIT 100"
    );
    assert_eq!(describe_sql("items", "sqlite"), "PRAGMA table_info(\"items\")");
    assert_eq!(drop_table_sql("main.items", "sqlite"), "DROP TABLE \"main\".\"items\"");
    assert!(show_schema_sql("smoke", "sqlite").contains("sqlite_master"));
  }

  #[test]
  fn quote_table_expr_quotes_names_with_spaces_or_parens() {
    assert_eq!(quote_table_expr("my table", "sqlite"), "\"my table\"");
    assert_eq!(quote_table_expr("sales.my table", "postgres"), "\"sales\".\"my table\"");
    assert_eq!(quote_table_expr("foo(bar)", "mysql"), "`foo(bar)`");
    assert_eq!(quote_table_expr("weird(name", "sqlite"), "\"weird(name\"");
    assert_eq!(
      quote_table_expr("read_csv('data.csv')", "duckdb"),
      "read_csv('data.csv')"
    );
  }

  #[test]
  fn show_schema_sql_filters_selected_database() {
    assert!(show_schema_sql("analytics", "mysql").contains("table_schema = 'analytics'"));
    assert!(show_schema_sql("analytics-tables", "mysql").contains("table_schema = 'analytics'"));
    assert!(show_schema_sql("analytics", "clickhouse").contains("database = 'analytics'"));
    assert!(show_schema_sql("other", "sqlite").contains("\"other\".sqlite_master"));
    assert!(show_schema_sql("main", "sqlite").contains("FROM sqlite_master"));
    assert!(show_schema_sql("memory", "duckdb").contains("table_catalog = 'memory'"));
    assert!(show_schema_sql("memory.main", "duckdb").contains("table_schema = 'main'"));
    assert!(show_schema_sql("app.sales", "postgres").contains("table_schema = 'sales'"));
  }

  #[test]
  fn wrap_sql_result_applies_where_order_and_extras() {
    let wrapped = wrap_sql_result(
      "SELECT * FROM items;",
      Some("qty + 1 AS qty1"),
      Some("category = 'veg'"),
      Some("\"id\" DESC"),
    );
    assert!(wrapped.contains("SELECT *, qty + 1 AS qty1 FROM"));
    assert!(wrapped.contains("SELECT * FROM items"));
    assert!(wrapped.contains("WHERE category = 'veg'"));
    assert!(wrapped.contains("ORDER BY \"id\" DESC"));
    assert_eq!(wrap_sql_result("SELECT 1;", None, None, None), "SELECT 1");
  }

  #[test]
  fn apply_vars_writes_missing_values_back() {
    let mut values = BTreeMap::new();
    values.insert("n".into(), vec!["7".into()]);
    let sql = apply_vars_to_sql("SELECT {{ n }} AS n", &values, &["n".into()]);
    assert!(sql.contains("@vars"));
    assert!(sql.contains("n: 7"));
    assert!(sql.contains("SELECT {{ n }} AS n"));
  }

  #[test]
  fn resolve_cte_preview_selects_named_cte() {
    let sql = "WITH t AS (SELECT 1 AS n) SELECT * FROM t";
    let offset = sql.rfind('t').unwrap();
    let preview = resolve_cte_preview(sql, offset, None, "postgres").unwrap();
    assert_eq!(preview.cte_name, "t");
    assert_eq!(preview.sql, "WITH t AS (SELECT 1 AS n)\nSELECT * FROM \"t\"");
  }

  #[test]
  fn quote_ident_for_mysql_uses_backticks() {
    assert_eq!(quote_ident_for("order items", "mysql"), "`order items`");
    assert_eq!(quote_ident_for("金额", "mysql"), "`金额`");
    assert_eq!(quote_ident_for("qty1", "mariadb"), "`qty1`");
    assert_eq!(quote_ident_for("qty1", "tidb"), "`qty1`");
    assert_eq!(quote_ident_for("order items", "postgres"), "\"order items\"");
    assert_eq!(quote_ident_for("order items", "cockroachdb"), "\"order items\"");
    assert_eq!(quote_ident_for("金额", "duckdb"), "\"金额\"");
  }

  #[test]
  fn dialect_family_explain_describe_and_schema() {
    assert_eq!(build_explain_sql("select 1", "mariadb", true), "EXPLAIN ANALYZE select 1");
    assert_eq!(build_explain_sql("select 1", "tidb", false), "EXPLAIN select 1");
    assert_eq!(
      build_explain_sql("select 1", "cockroachdb", true),
      "EXPLAIN (ANALYZE, BUFFERS) select 1"
    );
    assert_eq!(describe_sql("items", "mariadb"), "DESCRIBE `items`");
    assert_eq!(describe_sql("items", "tidb"), "DESCRIBE `items`");
    assert!(describe_sql("public.items", "cockroachdb").contains("table_schema = 'public'"));
    assert!(show_schema_sql("analytics", "mariadb").contains("table_schema = 'analytics'"));
    assert!(show_schema_sql("analytics", "tidb").contains("table_schema = 'analytics'"));
    assert!(show_schema_sql("app.sales", "cockroachdb").contains("table_schema = 'sales'"));
    assert_eq!(quote_table_expr("app.sales.orders", "cockroachdb"), "\"sales\".\"orders\"");
  }

  #[test]
  fn flatten_sql_collapses_multiline_queries_to_one_line() {
    assert_eq!(
      flatten_sql("SELECT *\nFROM users\nWHERE id = 1"),
      "SELECT * FROM users WHERE id = 1"
    );
    assert_eq!(flatten_sql("SELECT\r\n  id\r\nFROM t"), "SELECT id FROM t");
    assert_eq!(flatten_sql("  \n\t  "), "");
  }

  #[test]
  fn sql_preview_stays_single_line() {
    let preview = sql_preview("SELECT\n  id,\n  name\nFROM users", 40);
    assert!(!preview.contains('\n'));
    assert_eq!(preview, "SELECT id, name FROM users");
  }

  #[test]
  fn cte_preview_survives_non_ascii_dollar_quotes() {
    let sql = "WITH t AS (SELECT $$你好$$ AS n) SELECT * FROM t";
    let offset = sql.rfind('t').unwrap();
    let preview = resolve_cte_preview(sql, offset, None, "postgres").unwrap();
    assert_eq!(preview.cte_name, "t");
    assert!(preview.sql.contains("$$你好$$"));
  }
}
