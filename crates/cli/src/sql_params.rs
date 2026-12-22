use serde_json::Value;

pub fn bind_params(sql: &str, params: &[Value], dialect: &str) -> Result<String, String> {
  let placeholders = count_placeholders(sql);
  if placeholders != params.len() {
    return Err(format!(
      "SQL has {placeholders} '?' placeholders but {} params were provided",
      params.len()
    ));
  }
  if params.is_empty() {
    return Ok(sql.to_string());
  }
  let mut out = String::with_capacity(sql.len() + params.len() * 8);
  let mut chars = sql.chars().peekable();
  let mut index = 0usize;
  let mut in_single = false;
  let mut in_double = false;
  while let Some(ch) = chars.next() {
    if ch == '\'' && !in_double {
      in_single = !in_single;
      out.push(ch);
      continue;
    }
    if ch == '"' && !in_single {
      in_double = !in_double;
      out.push(ch);
      continue;
    }
    if ch == '?' && !in_single && !in_double {
      out.push_str(&literal(&params[index], dialect)?);
      index += 1;
      continue;
    }
    out.push(ch);
  }
  Ok(out)
}

pub fn parse_params(value: Option<&Value>) -> Result<Vec<Value>, String> {
  let Some(value) = value else {
    return Ok(vec![]);
  };
  if value.is_null() {
    return Ok(vec![]);
  }
  if let Some(text) = value.as_str() {
    let parsed: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    return parse_params(Some(&parsed));
  }
  value
    .as_array()
    .cloned()
    .ok_or_else(|| "params must be a JSON array".into())
}

fn count_placeholders(sql: &str) -> usize {
  let mut count = 0usize;
  let mut chars = sql.chars().peekable();
  let mut in_single = false;
  let mut in_double = false;
  while let Some(ch) = chars.next() {
    if ch == '\'' && !in_double {
      in_single = !in_single;
      continue;
    }
    if ch == '"' && !in_single {
      in_double = !in_double;
      continue;
    }
    if ch == '?' && !in_single && !in_double {
      count += 1;
    }
  }
  count
}

fn literal(value: &Value, dialect: &str) -> Result<String, String> {
  match value {
    Value::Null => Ok("NULL".into()),
    Value::Bool(flag) => Ok(if *flag { "TRUE" } else { "FALSE" }.into()),
    Value::Number(num) => Ok(num.to_string()),
    Value::String(text) => Ok(quote_string(text, dialect)),
    other => Ok(quote_string(&other.to_string(), dialect)),
  }
}

fn quote_string(value: &str, dialect: &str) -> String {
  let escaped = if matches!(dialect, "mysql" | "mariadb" | "tidb") {
    value.replace('\\', "\\\\").replace('\'', "''")
  } else {
    value.replace('\'', "''")
  };
  format!("'{escaped}'")
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn binds_question_marks_outside_strings() {
    let sql = bind_params(
      "SELECT * FROM items WHERE name = ? AND note = '?'",
      &[json!("O'Reilly")],
      "sqlite",
    )
    .unwrap();
    assert_eq!(
      sql,
      "SELECT * FROM items WHERE name = 'O''Reilly' AND note = '?'"
    );
  }

  #[test]
  fn rejects_placeholder_mismatch() {
    let err = bind_params("SELECT ?", &[], "sqlite").unwrap_err();
    assert!(err.contains("placeholders"));
  }
}
