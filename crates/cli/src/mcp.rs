use rmcp::model::{
  CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, GetPromptRequestParams,
  GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult, ListResourcesResult,
  ListToolsResult, PaginatedRequestParams, Prompt, PromptMessage, ReadResourceRequestParams,
  ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, Role, ServerCapabilities,
  ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, ServiceExt};
use serde_json::{Map, Value, json};

use crate::conn::ConnFlags;
use crate::ops::{self, SessionOpts, mcp_tool_names};
use crate::output::{OutputFormat, render_value};

#[derive(Clone)]
pub struct McpServer {
  pub defaults: ConnFlags,
  pub session: SessionOpts,
}

impl McpServer {
  pub async fn serve_stdio(self) -> anyhow::Result<()> {
    let running = self
      .serve(rmcp::transport::stdio())
      .await
      .map_err(|err| anyhow::anyhow!("MCP initialize failed: {err}"))?;
    running.waiting().await?;
    Ok(())
  }

  async fn call_named_tool(&self, name: &str, args: Value) -> CallToolResult {
    let Some(command) = tool_to_command(name) else {
      return CallToolResult::error(vec![ContentBlock::text(format!("unknown tool '{name}'"))]);
    };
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
    let mut tool_result = if is_error {
      CallToolResult::error(vec![ContentBlock::text(text)])
    } else {
      CallToolResult::success(vec![ContentBlock::text(text)])
    };
    tool_result.structured_content = Some(result);
    tool_result
  }
}

impl ServerHandler for McpServer {
  fn get_info(&self) -> ServerConfig {
    ServerConfig::new(
      ServerCapabilities::builder()
        .enable_tools()
        .enable_resources()
        .enable_prompts()
        .build(),
    )
    .with_server_info(Implementation::new(crate::CLI_NAME, crate::CLI_VERSION))
    .with_instructions(
      "Duckling MCP server. Start with duckling_list_connections to see saved desktop connections and CLI profiles, then pass connection on later tools. Prefer duckling_list_tables and duckling_describe_table before duckling_query. SQL is read-only unless allow_write is true. Logs go to stderr.",
    )
  }

  async fn list_tools(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListToolsResult, McpError> {
    Ok(ListToolsResult::with_all_items(tool_defs()))
  }

  async fn call_tool(
    &self,
    request: CallToolRequestParams,
    _context: RequestContext<RoleServer>,
  ) -> Result<CallToolResponse, McpError> {
    let args = request
      .arguments
      .map(Value::Object)
      .unwrap_or_else(|| json!({}));
    Ok(
      self
        .call_named_tool(request.name.as_ref(), args)
        .await
        .into(),
    )
  }

  async fn list_resources(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListResourcesResult, McpError> {
    Ok(ListResourcesResult::with_all_items(resource_defs()))
  }

  async fn read_resource(
    &self,
    request: ReadResourceRequestParams,
    _context: RequestContext<RoleServer>,
  ) -> Result<ReadResourceResponse, McpError> {
    let uri = request.uri;
    let command = match uri.as_str() {
      "duckling://dialects" => "dialects",
      "duckling://schema" => "schema",
      "duckling://tables" => "tables",
      "duckling://columns" => "schema",
      other => {
        return Err(McpError::resource_not_found(
          format!("unknown resource '{other}'"),
          None,
        ));
      }
    };
    let result = ops::dispatch(command, &self.defaults, &self.session, &json!({})).await;
    let text = serde_json::to_string_pretty(&result).unwrap_or_else(|_| result.to_string());
    Ok(
      ReadResourceResult::new(vec![
        ResourceContents::text(text, uri).with_mime_type("application/json"),
      ])
      .into(),
    )
  }

  async fn list_prompts(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: RequestContext<RoleServer>,
  ) -> Result<ListPromptsResult, McpError> {
    Ok(ListPromptsResult::with_all_items(prompt_defs()))
  }

  async fn get_prompt(
    &self,
    request: GetPromptRequestParams,
    _context: RequestContext<RoleServer>,
  ) -> Result<GetPromptResponse, McpError> {
    let text = match request.name.as_str() {
      "explore_database" => {
        "Explore the connected database: call duckling_list_tables, then duckling_describe_table for relevant tables, then duckling_query with a bounded SELECT. Keep queries read-only."
      }
      "profile_table" => {
        "Profile a table: duckling_describe_table, duckling_row_count, duckling_sample, then duckling_profile_column for interesting columns."
      }
      "write_safe_query" => {
        "Write a read-only SQL query for the user's question. Use duckling_format_sql, then duckling_explain, then duckling_query with a limit. Do not run writes unless the user explicitly asks and allow_write is set."
      }
      other => {
        return Err(McpError::invalid_params(
          format!("unknown prompt '{other}'"),
          None,
        ));
      }
    };
    Ok(
      GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
        .with_description(request.name)
        .into(),
    )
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

fn input_schema(extra: Value, required: &[&str]) -> Map<String, Value> {
  let mut props = conn_schema_props();
  if let (Some(base), Some(add)) = (props.as_object_mut(), extra.as_object()) {
    for (k, v) in add {
      base.insert(k.clone(), v.clone());
    }
  }
  json!({
    "type": "object",
    "properties": props,
    "required": required,
    "additionalProperties": true
  })
  .as_object()
  .cloned()
  .unwrap_or_default()
}

fn tool(name: &'static str, description: &'static str, extra: Value, required: &[&str]) -> Tool {
  Tool::new(name, description, input_schema(extra, required))
}

fn tool_defs() -> Vec<Tool> {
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

fn resource_defs() -> Vec<Resource> {
  vec![
    Resource::new("duckling://dialects", "dialects")
      .with_mime_type("application/json")
      .with_description("Supported dialects"),
    Resource::new("duckling://schema", "schema")
      .with_mime_type("application/json")
      .with_description("Schema tree for the default connection"),
    Resource::new("duckling://tables", "tables")
      .with_mime_type("application/json")
      .with_description("Tables for the default connection"),
    Resource::new("duckling://columns", "columns")
      .with_mime_type("application/json")
      .with_description("Schema tree including columns when available"),
  ]
}

fn prompt_defs() -> Vec<Prompt> {
  vec![
    Prompt::new(
      "explore_database",
      Some("Explore tables and write a first read-only query"),
      None,
    ),
    Prompt::new(
      "profile_table",
      Some("Profile a table with sample, counts, and column stats"),
      None,
    ),
    Prompt::new(
      "write_safe_query",
      Some("Draft, explain, and run a bounded read-only query"),
      None,
    ),
  ]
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
