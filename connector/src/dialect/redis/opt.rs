//! Redis scan, prefix, and command optimizations.

pub const SCAN_COUNT: u64 = 200;
pub const KEY_PAGE: usize = 500;
pub const PREVIEW_LIMIT: isize = 20;

pub fn reject_keys(command: &str) -> bool {
  command.eq_ignore_ascii_case("KEYS")
}

pub fn prefix_of(key: &str) -> String {
  key
    .split_once(':')
    .map(|(p, _)| p.to_string())
    .unwrap_or_else(|| "keys".to_string())
}

pub fn scan_pattern_for_table(table: &str) -> String {
  let prefix = table.rsplit('.').next().unwrap_or(table);
  if prefix == "keys" {
    "*".into()
  } else if prefix.contains('*') {
    prefix.to_string()
  } else {
    format!("{prefix}:*")
  }
}

pub fn scan_args(pattern: &str) -> [&str; 5] {
  ["SCAN", "0", "MATCH", pattern, "COUNT"]
}

pub fn db_index(database: Option<&str>) -> i64 {
  database
    .and_then(|d| d.trim_start_matches("db").parse().ok())
    .unwrap_or(0)
}

pub fn keyspace_name(index: i64) -> String {
  format!("db{index}")
}

pub fn preview_command(kind: &str) -> &'static str {
  match kind {
    "string" => "GET",
    "hash" => "HGETALL",
    "list" => "LRANGE",
    "set" => "SSCAN",
    "zset" => "ZRANGE",
    "stream" => "XLEN",
    _ => "TYPE",
  }
}

pub fn pipeline_meta_commands() -> [&'static str; 2] {
  ["TYPE", "TTL"]
}

pub fn parse_keyspace_line(line: &str) -> Option<String> {
  line
    .split(':')
    .next()
    .filter(|name| name.starts_with("db"))
    .map(|s| s.to_string())
}

pub fn quote_arg(value: &str) -> String {
  if value.chars().any(char::is_whitespace) {
    format!("\"{}\"", value.replace('"', "\\\""))
  } else {
    value.to_string()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn redis_round_01_rejects_keys() {
    assert!(reject_keys("KEYS"));
    assert!(!reject_keys("SCAN"));
  }

  #[test]
  fn redis_round_02_groups_prefixes() {
    assert_eq!(prefix_of("user:1"), "user");
    assert_eq!(prefix_of("plain"), "keys");
  }

  #[test]
  fn redis_round_03_scan_pattern() {
    assert_eq!(scan_pattern_for_table("user"), "user:*");
    assert_eq!(scan_pattern_for_table("keys"), "*");
  }

  #[test]
  fn redis_round_04_scan_count() {
    assert_eq!(SCAN_COUNT, 200);
    assert_eq!(scan_args("user:*")[0], "SCAN");
  }

  #[test]
  fn redis_round_05_db_index() {
    assert_eq!(db_index(Some("db3")), 3);
    assert_eq!(keyspace_name(3), "db3");
  }

  #[test]
  fn redis_round_06_type_preview_commands() {
    assert_eq!(preview_command("hash"), "HGETALL");
    assert_eq!(preview_command("set"), "SSCAN");
  }

  #[test]
  fn redis_round_07_pipeline_type_ttl() {
    assert_eq!(pipeline_meta_commands(), ["TYPE", "TTL"]);
  }

  #[test]
  fn redis_round_08_keyspace_info() {
    assert_eq!(
      parse_keyspace_line("db0:keys=2,expires=0"),
      Some("db0".into())
    );
  }

  #[test]
  fn redis_round_09_preview_limit() {
    assert_eq!(PREVIEW_LIMIT, 20);
    assert_eq!(KEY_PAGE, 500);
  }

  #[test]
  fn redis_round_10_quotes_whitespace_args() {
    assert_eq!(quote_arg("a b"), "\"a b\"");
  }
}
