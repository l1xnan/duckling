const SECRET_KEYS: &[&str] = &[
  "password",
  "passwd",
  "pwd",
  "token",
  "secret",
  "passphrase",
  "api_key",
  "apikey",
  "access_key",
  "private_key",
];

const SECRET_COLUMNS: &[&str] = &[
  "password",
  "password_hash",
  "passwd",
  "secret",
  "token",
  "api_key",
  "access_key",
  "ssn",
  "private_key",
];

pub fn redact_text(input: &str) -> String {
  let mut out = input.to_string();
  for key in SECRET_KEYS {
    out = redact_assignment(&out, key);
  }
  redact_url_userinfo(&out)
}

fn redact_assignment(input: &str, key: &str) -> String {
  let lower = input.to_ascii_lowercase();
  let mut result = String::with_capacity(input.len());
  let mut idx = 0;
  while let Some(pos) = lower[idx..].find(key) {
    let abs = idx + pos;
    result.push_str(&input[idx..abs + key.len()]);
    let rest = &input[abs + key.len()..];
    let trimmed = rest.trim_start();
    let skip = rest.len() - trimmed.len();
    if let Some(after_sep) = trimmed
      .strip_prefix('=')
      .or_else(|| trimmed.strip_prefix(':'))
    {
      result.push_str(&rest[..skip]);
      result.push(trimmed.chars().next().unwrap());
      let value = after_sep.trim_start();
      let value_skip = after_sep.len() - value.len();
      result.push_str(&after_sep[..value_skip]);
      let end = value
        .find(|c: char| c.is_whitespace() || c == '&' || c == '"' || c == '\'')
        .unwrap_or(value.len());
      if end > 0 {
        result.push_str("[REDACTED]");
        idx = abs + key.len() + skip + 1 + value_skip + end;
        continue;
      }
    }
    idx = abs + key.len();
  }
  result.push_str(&input[idx..]);
  result
}

fn redact_url_userinfo(input: &str) -> String {
  let mut out = String::new();
  let mut rest = input;
  while let Some(scheme) = rest.find("://") {
    out.push_str(&rest[..scheme + 3]);
    rest = &rest[scheme + 3..];
    if let Some(at) = rest.find('@') {
      let userinfo = &rest[..at];
      if userinfo.contains(':') {
        let user = userinfo.split(':').next().unwrap_or("");
        out.push_str(user);
        out.push_str(":[REDACTED]@");
        rest = &rest[at + 1..];
        continue;
      }
    }
  }
  out.push_str(rest);
  out
}

pub fn is_secret_column(name: &str) -> bool {
  let lower = name.to_ascii_lowercase();
  SECRET_COLUMNS
    .iter()
    .any(|k| lower == *k || lower.contains(k))
}

pub fn redact_json_value(value: &mut serde_json::Value) {
  match value {
    serde_json::Value::Object(map) => {
      let keys: Vec<String> = map.keys().cloned().collect();
      for key in keys {
        if is_secret_column(&key) {
          map.insert(key, serde_json::Value::String("[REDACTED]".into()));
        } else if let Some(child) = map.get_mut(&key) {
          redact_json_value(child);
        }
      }
    }
    serde_json::Value::Array(items) => {
      for item in items {
        redact_json_value(item);
      }
    }
    serde_json::Value::String(s) => {
      *s = redact_text(s);
    }
    _ => {}
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn redacts_password_assignment_and_url() {
    let text = redact_text("password=super-secret mysql://root:hunter2@127.0.0.1/db");
    assert!(!text.contains("super-secret"));
    assert!(!text.contains("hunter2"));
    assert!(text.contains("[REDACTED]"));
  }

  #[test]
  fn redacts_secret_columns() {
    let mut v = serde_json::json!({"password": "x", "name": "ok"});
    redact_json_value(&mut v);
    assert_eq!(v["password"], "[REDACTED]");
    assert_eq!(v["name"], "ok");
  }
}
