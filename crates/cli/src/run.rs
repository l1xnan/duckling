use std::process::ExitCode;

use std::path::Path;

use clap::{CommandFactory, FromArgMatches};
use serde_json::json;

use crate::args::{Cli, Command, ProfileCmd, TemplateCmd};
use crate::mcp::McpServer;
use crate::ops::{self, SessionOpts, read_sql_input};
use crate::output::{OutputFormat, print_value};

const CLI_COMMANDS: &[&str] = &[
  "version",
  "dialects",
  "doctor",
  "tools",
  "test",
  "capabilities",
  "databases",
  "schema",
  "tables",
  "columns",
  "all-columns",
  "describe",
  "indexes",
  "show-create",
  "related-tables",
  "search-schema",
  "query",
  "execute",
  "browse",
  "count",
  "sample",
  "profile-column",
  "find",
  "functions",
  "files",
  "export",
  "drop-table",
  "format",
  "explain",
  "validate-sql",
  "session",
  "query-history",
  "saved-queries",
  "template",
  "profile",
  "connections",
  "mcp",
  "help",
];

const CLI_FLAGS: &[&str] = &[
  "--dialect",
  "--url",
  "--path",
  "--connection",
  "--json",
  "--format",
  "--limit",
  "--offset",
  "--timeout-ms",
  "--read-only",
  "--allow-write",
  "--dry-run",
  "--config",
  "--app-data",
  "--app-id",
  "--host",
  "--port",
  "--database",
  "--username",
  "--password",
  "--password-env",
  "--uri",
  "--token",
  "--cwd",
  "--glob",
  "--ssl-mode",
  "--ssh-host",
  "-h",
  "--help",
  "-V",
  "--version",
];

pub fn invoked_bin_name(arg0: &str) -> String {
  Path::new(arg0)
    .file_stem()
    .and_then(|stem| stem.to_str())
    .unwrap_or(arg0)
    .to_ascii_lowercase()
}

pub fn is_cli_only_bin(arg0: &str) -> bool {
  matches!(invoked_bin_name(arg0).as_str(), "dk" | "duckling-cli")
}

fn cli_display_name() -> &'static str {
  match invoked_bin_name(&std::env::args().next().unwrap_or_default()).as_str() {
    "dk" => "dk",
    "duckling-cli" => "duckling-cli",
    _ => "duckling",
  }
}

fn parse_cli() -> Cli {
  let matches = Cli::command().name(cli_display_name()).get_matches();
  Cli::from_arg_matches(&matches).unwrap_or_else(|err| err.exit())
}

pub fn should_run_cli<I, S>(args: I) -> bool
where
  I: IntoIterator<Item = S>,
  S: AsRef<str>,
{
  let args: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
  if args.first().is_some_and(|arg0| is_cli_only_bin(arg0)) {
    return true;
  }
  for arg in args.iter().skip(1) {
    if arg == "--" {
      break;
    }
    let flag = arg.split('=').next().unwrap_or(arg);
    if CLI_FLAGS.contains(&flag) {
      return true;
    }
    if !arg.starts_with('-') {
      return CLI_COMMANDS.contains(&arg.as_str());
    }
  }
  false
}

pub fn ensure_cli_console() {
  #[cfg(windows)]
  attach_windows_console();
}

#[cfg(windows)]
fn attach_windows_console() {
  const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
  const STD_INPUT_HANDLE: i32 = -10;
  const STD_OUTPUT_HANDLE: i32 = -11;
  const STD_ERROR_HANDLE: i32 = -12;
  const GENERIC_READ: u32 = 0x8000_0000;
  const GENERIC_WRITE: u32 = 0x4000_0000;
  const FILE_SHARE_READ: u32 = 0x0000_0001;
  const FILE_SHARE_WRITE: u32 = 0x0000_0002;
  const OPEN_EXISTING: u32 = 3;
  const INVALID_HANDLE_VALUE: isize = -1;

  #[link(name = "kernel32")]
  unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
    fn AllocConsole() -> i32;
    fn GetStdHandle(std_handle: i32) -> isize;
    fn SetStdHandle(std_handle: i32, handle: isize) -> i32;
    fn CreateFileW(
      file_name: *const u16,
      desired_access: u32,
      share_mode: u32,
      security_attributes: *mut core::ffi::c_void,
      creation_disposition: u32,
      flags_and_attributes: u32,
      template_file: isize,
    ) -> isize;
  }

  fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(std::iter::once(0)).collect()
  }

  fn missing_std_handle(std_handle: i32) -> bool {
    unsafe {
      let handle = GetStdHandle(std_handle);
      handle == 0 || handle == INVALID_HANDLE_VALUE
    }
  }

  fn reopen(name: &str, access: u32, std_handle: i32) {
    if !missing_std_handle(std_handle) {
      return;
    }
    let path = wide(name);
    unsafe {
      let handle = CreateFileW(
        path.as_ptr(),
        access,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        std::ptr::null_mut(),
        OPEN_EXISTING,
        0,
        0,
      );
      if handle != 0 && handle != INVALID_HANDLE_VALUE {
        let _ = SetStdHandle(std_handle, handle);
      }
    }
  }

  unsafe {
    if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
      let _ = AllocConsole();
    }
  }
  reopen("CONIN$", GENERIC_READ | GENERIC_WRITE, STD_INPUT_HANDLE);
  reopen("CONOUT$", GENERIC_READ | GENERIC_WRITE, STD_OUTPUT_HANDLE);
  reopen("CONOUT$", GENERIC_READ | GENERIC_WRITE, STD_ERROR_HANDLE);
}

pub fn run_cli() -> ExitCode {
  ensure_cli_console();
  let runtime = match tokio::runtime::Runtime::new() {
    Ok(rt) => rt,
    Err(err) => {
      eprintln!("{err}");
      return ExitCode::FAILURE;
    }
  };
  runtime.block_on(async {
    let cli = parse_cli();
    crate::app_data::set_cli_overrides(cli.conn.app_data.as_deref(), cli.conn.app_id.as_deref());
    match run(cli).await {
      Ok(()) => ExitCode::SUCCESS,
      Err(err) => {
        eprintln!("{}", crate::redact::redact_text(&err.to_string()));
        ExitCode::FAILURE
      }
    }
  })
}

async fn run(cli: Cli) -> anyhow::Result<()> {
  let format = if cli.json {
    OutputFormat::Json
  } else if let Some(fmt) = cli.format.as_deref() {
    OutputFormat::parse(fmt)?
  } else {
    OutputFormat::default_for_stdout()
  };

  let mut session = SessionOpts {
    limit: cli.limit.clamp(1, 10_000),
    offset: cli.offset,
    timeout_ms: cli.timeout_ms,
    read_only: cli.read_only,
    allow_write: cli.allow_write,
    dry_run: cli.dry_run,
    max_bytes: 10 * 1024 * 1024,
  };

  if let Command::Mcp { mcp_read_only } = cli.command {
    session.read_only = mcp_read_only && !cli.allow_write;
    session.allow_write = cli.allow_write;
    eprintln!("duckling MCP server listening on stdio");
    let server = McpServer::new(cli.conn, session);
    return server.serve_stdio().await;
  }

  let (command, params) = command_params(&cli.command)?;
  let result = ops::dispatch(command, &cli.conn, &session, &params).await;
  if result.get("ok").and_then(|v| v.as_bool()) == Some(false) {
    if matches!(format, OutputFormat::Json) {
      print_value(&result, format)?;
    }
    anyhow::bail!(
      result
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("command failed")
        .to_string()
    );
  }

  let printable = result.get("data").cloned().unwrap_or(result);
  print_value(&printable, format)?;
  Ok(())
}

fn command_params(command: &Command) -> anyhow::Result<(&'static str, serde_json::Value)> {
  Ok(match command {
    Command::Version => ("version", json!({})),
    Command::Dialects => ("dialects", json!({})),
    Command::Doctor => ("doctor", json!({})),
    Command::Tools => ("tools", json!({})),
    Command::Test => ("test", json!({})),
    Command::Capabilities => ("capabilities", json!({})),
    Command::Databases => ("databases", json!({})),
    Command::Schema => ("schema", json!({})),
    Command::Tables => ("tables", json!({})),
    Command::Columns { table, schema } => ("columns", json!({ "table": table, "schema": schema })),
    Command::AllColumns => ("all_columns", json!({})),
    Command::Describe { table, schema } => {
      ("describe", json!({ "table": table, "schema": schema }))
    }
    Command::Indexes { table, schema } => ("indexes", json!({ "table": table, "schema": schema })),
    Command::ShowCreate { table, schema } => {
      ("show_create", json!({ "table": table, "schema": schema }))
    }
    Command::RelatedTables { table, schema } => (
      "related_tables",
      json!({ "table": table, "schema": schema }),
    ),
    Command::SearchSchema { pattern } => ("search_schema", json!({ "pattern": pattern })),
    Command::Query {
      sql,
      sql_file,
      params,
    } => (
      "query",
      json!({
        "sql": read_sql_input(sql.clone(), sql_file.clone())?,
        "params": params
      }),
    ),
    Command::Execute {
      sql,
      sql_file,
      params,
    } => (
      "execute",
      json!({
        "sql": read_sql_input(sql.clone(), sql_file.clone())?,
        "params": params
      }),
    ),
    Command::Browse {
      table,
      where_,
      order_by,
      select_extras,
    } => (
      "browse",
      json!({
        "table": table,
        "where": where_,
        "order_by": order_by,
        "select_extras": select_extras
      }),
    ),
    Command::Count { table, where_ } => ("count", json!({ "table": table, "where": where_ })),
    Command::Sample { table } => ("sample", json!({ "table": table })),
    Command::ProfileColumn { table, column } => (
      "profile_column",
      json!({ "table": table, "column": column }),
    ),
    Command::Find { value, path } => ("find", json!({ "value": value, "path": path })),
    Command::Functions => ("functions", json!({})),
    Command::Files { path } => ("files", json!({ "path": path })),
    Command::Export {
      sql,
      sql_file,
      file,
      export_format,
    } => (
      "export",
      json!({
        "sql": read_sql_input(sql.clone(), sql_file.clone())?,
        "file": file,
        "export_format": export_format
      }),
    ),
    Command::DropTable { table, schema } => {
      ("drop_table", json!({ "table": table, "schema": schema }))
    }
    Command::Format { sql } => (
      "format",
      json!({ "sql": read_sql_input(sql.clone(), None)? }),
    ),
    Command::Explain {
      sql,
      analyze,
      params,
    } => (
      "explain",
      json!({
        "sql": read_sql_input(sql.clone(), None)?,
        "analyze": analyze,
        "params": params
      }),
    ),
    Command::ValidateSql { sql } => (
      "validate_sql",
      json!({ "sql": read_sql_input(sql.clone(), None)? }),
    ),
    Command::Session => ("session", json!({})),
    Command::QueryHistory => ("query_history", json!({})),
    Command::SavedQueries => ("saved_queries", json!({})),
    Command::Template { action } => match action {
      TemplateCmd::Analyze { sql } => (
        "template_analyze",
        json!({ "sql": read_sql_input(sql.clone(), None)? }),
      ),
      TemplateCmd::Expand { sql, vars } => (
        "template_expand",
        json!({ "sql": read_sql_input(sql.clone(), None)?, "vars": vars }),
      ),
    },
    Command::Connections => ("connection_list", json!({})),
    Command::Profile { action } => match action {
      ProfileCmd::List => ("profile_list", json!({})),
      ProfileCmd::Show { name } => ("profile_show", json!({ "name": name })),
      ProfileCmd::Add { name } => ("profile_add", json!({ "name": name })),
      ProfileCmd::Remove { name } => ("profile_remove", json!({ "name": name })),
      ProfileCmd::Default { name } => ("profile_default", json!({ "name": name })),
    },
    Command::Mcp { .. } => unreachable!(),
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn detects_cli_invocations() {
    assert!(should_run_cli(["duckling", "mcp"]));
    assert!(should_run_cli(["duckling", "query", "select 1"]));
    assert!(should_run_cli([
      "duckling",
      "--dialect",
      "sqlite",
      "tables"
    ]));
    assert!(should_run_cli([
      "duckling",
      "--path",
      "./demo.db",
      "tables"
    ]));
    assert!(should_run_cli(["duckling", "--help"]));
    assert!(!should_run_cli(["duckling"]));
    assert!(!should_run_cli(["duckling", "/tmp/demo.duckdb"]));
    assert!(!should_run_cli(["duckling", "demo.parquet"]));
    assert!(should_run_cli(["dk"]));
    assert!(should_run_cli(["/usr/local/bin/dk"]));
    assert!(should_run_cli(["dk.exe", "query", "select 1"]));
    assert!(should_run_cli(["duckling-cli"]));
    assert!(is_cli_only_bin("dk"));
    assert!(!is_cli_only_bin("duckling"));
    assert!(!is_cli_only_bin("duckling-gpui"));
    assert!(should_run_cli(["duckling-gpui", "mcp"]));
    assert!(should_run_cli(["duckling-gpui", "--help"]));
    assert!(should_run_cli(["duckling-gpui", "connections"]));
    assert!(should_run_cli([
      "/tmp/duckling-gpui",
      "--app-data",
      "/tmp/gpui-data",
      "query",
      "select 1"
    ]));
    assert!(!should_run_cli(["duckling-gpui"]));
    assert!(!should_run_cli(["duckling-gpui", "/tmp/demo.duckdb"]));
    assert!(!should_run_cli(["duckling-gpui", "demo.parquet"]));
  }
}
