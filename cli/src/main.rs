use std::process::ExitCode;

use clap::Parser;
use duckling_cli::args::{Cli, Command, ProfileCmd, TemplateCmd};
use duckling_cli::mcp::McpServer;
use duckling_cli::ops::{self, SessionOpts, read_sql_input};
use duckling_cli::output::{OutputFormat, print_value};
use serde_json::json;

#[tokio::main]
async fn main() -> ExitCode {
  let cli = Cli::parse();
  match run(cli).await {
    Ok(()) => ExitCode::SUCCESS,
    Err(err) => {
      eprintln!("{}", duckling_cli::redact::redact_text(&err.to_string()));
      ExitCode::FAILURE
    }
  }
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
    eprintln!("duckling-cli MCP server listening on stdio");
    let server = McpServer {
      defaults: cli.conn,
      session,
    };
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
    Command::Query { sql, sql_file } => (
      "query",
      json!({ "sql": read_sql_input(sql.clone(), sql_file.clone())? }),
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
    Command::Explain { sql, analyze } => (
      "explain",
      json!({ "sql": read_sql_input(sql.clone(), None)?, "analyze": analyze }),
    ),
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
