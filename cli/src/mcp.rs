use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::conn::ConnFlags;
use crate::ops::{self, SessionOpts, mcp_tool_names};
use crate::output::{OutputFormat, render_value};

pub struct McpServer {
  pub defaults: ConnFlags,
  pub session: SessionOpts,
}

impl McpServer {
  pub async fn serve_stdio(self) -> anyhow::Result<()> {
    let stdin = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut reader = stdin;
    loop {
      let Some(msg) = read_message(&mut reader).await? else {
        break;
      };
      if let Some(response) = self.handle(msg).await {
        write_message(&mut stdout, &response).await?;
      }
    }
    Ok(())
  }

  async fn handle(&self, msg: Value) -> Option<Value> {
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = msg.get("id").cloned();
    if method.starts_with("notifications/") || id.is_none() && method != "ping" {
      if method == "notifications/initialized" || method.starts_with("notifications/") {
        return None;
      }
    }
    let result = match method {
      "initialize" => Ok(self.initialize(&msg)),
      "ping" => Ok(json!({})),
      "tools/list" => Ok(json!({ "tools": tool_defs() })),
      "tools/call" => {
        self
          .tools_call(msg.get("params").cloned().unwrap_or(json!({})))
          .await
      }
      "resources/list" => Ok(json!({ "resources": resource_defs() })),
      "resources/read" => {
        self
          .resources_read(msg.get("params").cloned().unwrap_or(json!({})))
          .await
      }
      "prompts/list" => Ok(json!({ "prompts": prompt_defs() })),
      "prompts/get" => self.prompts_get(msg.get("params").cloned().unwrap_or(json!({}))),
      other => Err(format!("method not found: {other}")),
    };

    let id = id.unwrap_or(Value::Null);
    Some(match result {
      Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
      Err(err) => json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": -32000, "message": err }
      }),
    })
  }

  fn initialize(&self, msg: &Value) -> Value {
    let requested = msg
      .pointer("/params/protocolVersion")
      .and_then(|v| v.as_str())
      .unwrap_or("2024-11-05");
    json!({
      "protocolVersion": requested,
      "capabilities": {
        "tools": { "listChanged": false },
        "resources": { "listChanged": false },
        "prompts": { "listChanged": false }
      },
      "serverInfo": {
        "name": crate::CLI_NAME,
        "version": crate::CLI_VERSION
      },
      "instructions": "Duckling MCP server. Start with duckling_list_connections to see saved desktop connections and CLI profiles, then pass connection on later tools. Prefer duckling_list_tables and duckling_describe_table before duckling_query. SQL is read-only unless allow_write is true. Logs go to stderr."
    })
  }

  async fn tools_call(&self, params: Value) -> Result<Value, String> {
    let name = params
      .get("name")
      .and_then(|v| v.as_str())
      .ok_or_else(|| "missing tool name".to_string())?;
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    let command = tool_to_command(name).ok_or_else(|| format!("unknown tool '{name}'"))?;
    let flags = ops::merge_mcp_flags(&self.defaults, &args);
    let session = ops::session_from_params(&self.session, &args);
    let result = ops::dispatch(command, &flags, &session, &args).await;
    let is_error = result.get("ok").and_then(|v| v.as_bool()) == Some(false);
    let format = args
      .get("format")
      .and_then(|v| v.as_str())
      .and_then(|s| OutputFormat::parse(s).ok())
      .unwrap_or(OutputFormat::Json);
    let text = render_value(&result, format).unwrap_or_else(|_| result.to_string());
    Ok(json!({
      "content": [{ "type": "text", "text": text }],
      "structuredContent": result,
      "isError": is_error
    }))
  }

  async fn resources_read(&self, params: Value) -> Result<Value, String> {
    let uri = params
      .get("uri")
      .and_then(|v| v.as_str())
      .ok_or_else(|| "missing uri".to_string())?;
    let command = match uri {
      "duckling://dialects" => "dialects",
      "duckling://schema" => "schema",
      "duckling://tables" => "tables",
      "duckling://columns" => "schema",
      other => return Err(format!("unknown resource '{other}'")),
    };
    let result = ops::dispatch(command, &self.defaults, &self.session, &json!({})).await;
    Ok(json!({
      "contents": [{
        "uri": uri,
        "mimeType": "application/json",
        "text": serde_json::to_string_pretty(&result).unwrap_or_else(|_| result.to_string())
      }]
    }))
  }

  fn prompts_get(&self, params: Value) -> Result<Value, String> {
    let name = params
      .get("name")
      .and_then(|v| v.as_str())
      .ok_or_else(|| "missing prompt name".to_string())?;
    let text = match name {
      "explore_database" => {
        "Explore the connected database: call duckling_list_tables, then duckling_describe_table for relevant tables, then duckling_query with a bounded SELECT. Keep queries read-only."
      }
      "profile_table" => {
        "Profile a table: duckling_describe_table, duckling_row_count, duckling_sample, then duckling_profile_column for interesting columns."
      }
      "write_safe_query" => {
        "Write a read-only SQL query for the user's question. Use duckling_format_sql, then duckling_explain, then duckling_query with a limit. Do not run writes unless the user explicitly asks and allow_write is set."
      }
      other => return Err(format!("unknown prompt '{other}'")),
    };
    Ok(json!({
      "description": name,
      "messages": [{
        "role": "user",
        "content": { "type": "text", "text": text }
      }]
    }))
  }
}

fn tool_to_command(name: &str) -> Option<&'static str> {
  Some(match name {
    "duckling_doctor" => "doctor",
    "duckling_list_dialects" => "dialects",
    "duckling_test_connection" => "test",
    "duckling_capabilities" => "capabilities",
    "duckling_list_databases" => "databases",
    "duckling_schema" => "schema",
    "duckling_list_tables" => "tables",
    "duckling_describe_table" => "describe",
    "duckling_all_columns" => "all_columns",
    "duckling_query" => "query",
    "duckling_browse_table" => "browse",
    "duckling_row_count" => "count",
    "duckling_sample" => "sample",
    "duckling_profile_column" => "profile_column",
    "duckling_find" => "find",
    "duckling_list_functions" => "functions",
    "duckling_list_files" => "files",
    "duckling_export" => "export",
    "duckling_drop_table" => "drop_table",
    "duckling_format_sql" => "format",
    "duckling_explain" => "explain",
    "duckling_analyze_template" => "template_analyze",
    "duckling_expand_template" => "template_expand",
    "duckling_list_profiles" => "profile_list",
    "duckling_list_connections" => "connection_list",
    _ => return None,
  })
}

fn conn_schema_props() -> Value {
  json!({
    "connection": { "type": "string", "description": "Saved desktop connection id/name or CLI profile" },
    "url": { "type": "string", "description": "Connection URL" },
    "dialect": { "type": "string" },
    "path": { "type": "string" },
    "host": { "type": "string" },
    "port": { "type": "string" },
    "database": { "type": "string" },
    "username": { "type": "string" },
    "password": { "type": "string" },
    "limit": { "type": "integer", "minimum": 1, "maximum": 10000 },
    "offset": { "type": "integer", "minimum": 0 },
    "timeout_ms": { "type": "integer" },
    "read_only": { "type": "boolean" },
    "allow_write": { "type": "boolean" },
    "dry_run": { "type": "boolean" },
    "format": { "type": "string", "enum": ["json", "table", "csv", "tsv", "markdown"] }
  })
}

fn tool(name: &str, description: &str, extra: Value, required: &[&str]) -> Value {
  let mut props = conn_schema_props();
  if let (Some(base), Some(add)) = (props.as_object_mut(), extra.as_object()) {
    for (k, v) in add {
      base.insert(k.clone(), v.clone());
    }
  }
  json!({
    "name": name,
    "description": description,
    "inputSchema": {
      "type": "object",
      "properties": props,
      "required": required,
      "additionalProperties": true
    }
  })
}

fn tool_defs() -> Vec<Value> {
  let _ = mcp_tool_names();
  vec![
    tool(
      "duckling_doctor",
      "Check CLI config, profiles, and optional connection health.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_list_dialects",
      "List supported Duckling dialects.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_test_connection",
      "Open a connection and run a lightweight health check.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_capabilities",
      "Show dialect capability flags.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_list_databases",
      "List databases or schemas.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_schema",
      "Return the full schema tree.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_list_tables",
      "List tables, views, and files.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_describe_table",
      "Describe a table: columns and row count.",
      json!({"table":{"type":"string"},"schema":{"type":"string"}}),
      &["table"],
    ),
    tool(
      "duckling_all_columns",
      "Return schema metadata useful for column discovery.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_query",
      "Run SQL. Read-only by default. Returns rows, totals, truncation, and next_offset.",
      json!({"sql":{"type":"string"}}),
      &["sql"],
    ),
    tool(
      "duckling_browse_table",
      "Browse a table with optional where/order_by and pagination.",
      json!({"table":{"type":"string"},"where":{"type":"string"},"order_by":{"type":"string"}}),
      &["table"],
    ),
    tool(
      "duckling_row_count",
      "Count rows in a table.",
      json!({"table":{"type":"string"},"where":{"type":"string"}}),
      &["table"],
    ),
    tool(
      "duckling_sample",
      "Return a dialect-aware sample of table rows.",
      json!({"table":{"type":"string"}}),
      &["table"],
    ),
    tool(
      "duckling_profile_column",
      "Compute column stats and top values.",
      json!({"table":{"type":"string"},"column":{"type":"string"}}),
      &["table", "column"],
    ),
    tool(
      "duckling_find",
      "Search for a value across tables or files.",
      json!({"value":{"type":"string"},"path":{"type":"string"}}),
      &["value"],
    ),
    tool(
      "duckling_list_functions",
      "List SQL functions for the connection.",
      json!({}),
      &[],
    ),
    tool(
      "duckling_list_files",
      "List files for folder/quack connections.",
      json!({"path":{"type":"string"}}),
      &[],
    ),
    tool(
      "duckling_export",
      "Export a query to csv/tsv/json/parquet/xlsx.",
      json!({"sql":{"type":"string"},"file":{"type":"string"},"export_format":{"type":"string"}}),
      &["sql", "file"],
    ),
    tool(
      "duckling_drop_table",
      "Drop a table. Requires allow_write=true.",
      json!({"table":{"type":"string"},"schema":{"type":"string"},"allow_write":{"type":"boolean"}}),
      &["table"],
    ),
    tool(
      "duckling_format_sql",
      "Format SQL text.",
      json!({"sql":{"type":"string"}}),
      &["sql"],
    ),
    tool(
      "duckling_explain",
      "Run EXPLAIN for a statement.",
      json!({"sql":{"type":"string"},"analyze":{"type":"boolean"}}),
      &["sql"],
    ),
    tool(
      "duckling_analyze_template",
      "Analyze SQL template placeholders and @vars.",
      json!({"sql":{"type":"string"}}),
      &["sql"],
    ),
    tool(
      "duckling_expand_template",
      "Expand a SQL template into statements.",
      json!({"sql":{"type":"string"},"vars":{"type":"object"}}),
      &["sql"],
    ),
    tool(
      "duckling_list_profiles",
      "List named CLI connection profiles and saved desktop connections (secrets omitted).",
      json!({}),
      &[],
    ),
    tool(
      "duckling_list_connections",
      "List saved desktop connections and CLI profiles. Pass connection on later tools.",
      json!({}),
      &[],
    ),
  ]
}

fn resource_defs() -> Vec<Value> {
  vec![
    json!({"uri":"duckling://dialects","name":"dialects","mimeType":"application/json","description":"Supported dialects"}),
    json!({"uri":"duckling://schema","name":"schema","mimeType":"application/json","description":"Schema tree for the default connection"}),
    json!({"uri":"duckling://tables","name":"tables","mimeType":"application/json","description":"Tables for the default connection"}),
    json!({"uri":"duckling://columns","name":"columns","mimeType":"application/json","description":"Schema tree including columns when available"}),
  ]
}

fn prompt_defs() -> Vec<Value> {
  vec![
    json!({"name":"explore_database","description":"Explore tables and write a first read-only query"}),
    json!({"name":"profile_table","description":"Profile a table with sample, counts, and column stats"}),
    json!({"name":"write_safe_query","description":"Draft, explain, and run a bounded read-only query"}),
  ]
}

async fn read_message<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> anyhow::Result<Option<Value>> {
  let mut first = String::new();
  loop {
    first.clear();
    let n = reader.read_line(&mut first).await?;
    if n == 0 {
      return Ok(None);
    }
    if !first.trim().is_empty() {
      break;
    }
  }
  let trimmed = first.trim();
  if trimmed.starts_with('{') {
    return Ok(Some(serde_json::from_str(trimmed)?));
  }
  if trimmed.to_ascii_lowercase().starts_with("content-length:") {
    let len: usize = trimmed
      .split(':')
      .nth(1)
      .unwrap_or("0")
      .trim()
      .parse()
      .unwrap_or(0);
    loop {
      let mut line = String::new();
      let n = reader.read_line(&mut line).await?;
      if n == 0 || line.trim().is_empty() {
        break;
      }
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    return Ok(Some(serde_json::from_slice(&buf)?));
  }
  anyhow::bail!("invalid MCP frame")
}

async fn write_message<W: AsyncWriteExt + Unpin>(
  writer: &mut W,
  value: &Value,
) -> anyhow::Result<()> {
  let mut body = serde_json::to_vec(value)?;
  body.push(b'\n');
  writer.write_all(&body).await?;
  writer.flush().await?;
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn maps_tools_to_commands() {
    assert_eq!(tool_to_command("duckling_query"), Some("query"));
    assert_eq!(
      tool_to_command("duckling_list_connections"),
      Some("connection_list")
    );
    assert!(tool_defs().len() >= 20);
  }
}
