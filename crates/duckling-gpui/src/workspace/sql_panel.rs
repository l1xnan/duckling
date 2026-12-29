use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use duckling_core::payload::DialectPayload;
use duckling_core::sql_template::{analyze_sql_template, expand_sql_template, AnalyzeSqlTemplateResult};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::dock::{
  BasePanel,
  Panel, PanelEvent, PanelInfo, PanelState,
};
use gpui_kit::component::form::{field, Form};
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState, TabSize};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::toolbar::Toolbar;
use gpui_kit::component::{
  v_flex, ActiveTheme as _, IconName, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;

use crate::actions::*;
use crate::editor::attach_completion;
use crate::model::SchemaCache;
use crate::persist::{
  new_id, now_ms, QueryRun, SqlBookmark,
};
use crate::runtime::Runtime;
use crate::sql::{apply_vars_to_sql, build_explain_sql, merge_macro_values, resolve_cte_preview, sql_to_run};
use super::helpers::*;
use super::result_panel::ResultPanel;
use super::{
  cancel_window_requests, current_workspace, read_workspace_snapshot, workspace_for_id,
};

pub struct SqlPanel {
  focus: FocusHandle,
  editor: Entity<EditorState>,
  runtime: Runtime,
  payload: Option<DialectPayload>,
  session_schema: Option<String>,
  split: bool,
  formatter: String,
  sqlfmt_path: String,
  scratch_id: String,
  dirty: bool,
  saved_sql: String,
  scratch_save_error: Option<String>,
  file_path: Option<String>,
  task: Option<Task<()>>,
  autosave_task: Option<Task<()>>,
  request_id: u64,
  results: Vec<Entity<ResultPanel>>,
  active_result: usize,
  window_id: WindowId,
  _subscriptions: Vec<Subscription>,
}

impl SqlPanel {
  pub(in crate::workspace) fn new(
    sql: String,
    runtime: Runtime,
    schema: Arc<Mutex<SchemaCache>>,
    payload: Option<DialectPayload>,
    session_schema: Option<String>,
    split: bool,
    formatter: String,
    sqlfmt_path: String,
    scratch_id: String,
    file_path: Option<String>,
    cursor: Option<usize>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let editor = cx.new(|cx| {
      let mut state = EditorState::new(window, cx)
        .language("sql")
        .line_number(true)
        .folding(true)
        .tab_size(TabSize {
          tab_size: 2,
          hard_tabs: false,
        })
        .default_value(sql.clone());
      attach_completion(&mut state, schema);
      if let Some(cursor) = cursor {
        state.set_selected_range(cursor..cursor, cx);
      }
      state
    });
    let mut this = Self {
      focus: cx.focus_handle().tab_stop(true),
      editor,
      runtime,
      payload,
      session_schema,
      split,
      formatter,
      sqlfmt_path,
      scratch_id,
      dirty: false,
      saved_sql: sql,
      scratch_save_error: None,
      file_path,
      task: None,
      autosave_task: None,
      request_id: 0,
      results: Vec::new(),
      active_result: 0,
      window_id: window.window_handle().window_id(),
      _subscriptions: Vec::new(),
    };
    this.bind_editor(cx);
    this
  }

  fn bind_editor(&mut self, cx: &mut Context<Self>) {
    self._subscriptions.push(cx.subscribe(&self.editor, |this, _, event, cx| {
      match event {
        InputEvent::Change => this.on_editor_changed(cx),
        InputEvent::Blur => this.flush_scratch(cx),
        _ => {}
      }
    }));
  }

  fn on_editor_changed(&mut self, cx: &mut Context<Self>) {
    let sql = self.editor.read(cx).value().to_string();
    self.dirty = sql != self.saved_sql;
    if self.file_path.is_none() && self.dirty {
      self.schedule_scratch_autosave(cx);
    }
    cx.notify();
  }

  fn schedule_scratch_autosave(&mut self, cx: &mut Context<Self>) {
    self.autosave_task = Some(cx.spawn(async move |this, cx| {
      cx.background_executor().timer(Duration::from_millis(400)).await;
      let _ = this.update(cx, |this, cx| this.flush_scratch(cx));
    }));
  }

  pub(in crate::workspace) fn flush_scratch(&mut self, cx: &mut Context<Self>) {
    if self.file_path.is_some() {
      return;
    }
    let sql = self.editor.read(cx).value().to_string();
    if sql == self.saved_sql {
      self.dirty = false;
      return;
    }
    match duckling_core::files::write_scratch_sql(&self.runtime.engine.data_dir, &self.scratch_id, sql.clone()) {
      Ok(_) => {
        self.saved_sql = sql;
        self.dirty = false;
        self.scratch_save_error = None;
        if let Some(ws) = workspace_for_id(self.window_id, cx).or_else(|| current_workspace(cx)) {
          ws.update(cx, |this, cx| {
            this.workspace.last_scratch_id = Some(self.scratch_id.clone());
            this.persist_all_and_sync(cx);
            this.rebuild_sql_tree(cx);
          });
        }
      }
      Err(err) => {
        self.dirty = true;
        self.scratch_save_error = Some(err);
      }
    }
    cx.notify();
  }

  fn current_sql(&self, cx: &App) -> String {
    let text = self.editor.read(cx).value().to_string();
    let range = self.editor.read(cx).selected_range();
    let selected = if range.start != range.end {
      text.get(range.start..range.end).map(|s| s.to_string())
    } else {
      None
    };
    sql_to_run(&text, selected.as_deref(), range.end, self.split)
  }

  pub(in crate::workspace) fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.run_query(false, window, cx);
  }

  fn run_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.run_query(true, window, cx);
  }

  fn run_query(&mut self, new_tab: bool, window: &mut Window, cx: &mut Context<Self>) {
    if self.payload.is_none() {
      window.push_notification(
        (
          NotificationType::Warning,
          rust_i18n::t!("app.select_connection").to_string(),
        ),
        cx,
      );
      return;
    }
    let sql = self.current_sql(cx);
    if sql.is_empty() {
      return;
    }
    match analyze_sql_template(&sql) {
      Ok(info) if info.has_template && !info.missing.is_empty() => {
        self.prompt_missing_vars(sql, info, new_tab, window, cx);
      }
      Ok(info) if info.has_template => {
        self.execute_template(sql, None, new_tab, window, cx);
      }
      _ => self.execute_statements(sql.clone(), vec![sql], new_tab, window, cx),
    }
  }

  fn prompt_missing_vars(
    &mut self,
    sql: String,
    info: AnalyzeSqlTemplateResult,
    new_tab: bool,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let inputs: Vec<(String, Entity<InputState>)> = info
      .missing
      .iter()
      .map(|name| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(name.clone()));
        (name.clone(), input)
      })
      .collect();
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, _| {
      let mut form = Form::vertical();
      for (name, input) in &inputs {
        form = form.child(
          field()
            .label(name.clone())
            .child(Input::new(input)),
        );
      }
      let inputs = inputs.clone();
      let view = view.clone();
      let sql = sql.clone();
      let info = info.clone();
      dialog
        .title(rust_i18n::t!("app.missing_vars").to_string())
        .w(px(420.))
        .child(form)
        .footer(
          DialogFooter::new()
            .child(
              Button::new("template-vars-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("template-vars-apply")
                .primary()
                .label(rust_i18n::t!("app.run").to_string())
                .on_click({
                  let inputs = inputs.clone();
                  let view = view.clone();
                  let sql = sql.clone();
                  let info = info.clone();
                  move |_, window, cx| {
                    let mut filled = BTreeMap::new();
                    for (name, input) in &inputs {
                      let value = input.read(cx).value().trim().to_string();
                      if value.is_empty() {
                        return;
                      }
                      filled.insert(name.clone(), vec![value]);
                    }
                    let merged = merge_macro_values(&info.provided, &filled);
                    let next = apply_vars_to_sql(&info.template_body, &merged, &info.placeholders);
                    if let Some(panel) = view.upgrade() {
                      panel.update(cx, |this, cx| {
                        this.write_template_sql(&sql, &next, window, cx);
                        this.execute_template(next, None, new_tab, window, cx);
                      });
                    }
                    window.close_dialog(cx);
                  }
                }),
            ),
        )
    });
  }

  fn write_template_sql(&mut self, original: &str, next: &str, window: &mut Window, cx: &mut Context<Self>) {
    let full = self.editor.read(cx).value().to_string();
    let range = self.editor.read(cx).selected_range();
    let replaced = if range.start != range.end {
      let selected = full.get(range.start..range.end).unwrap_or("").trim();
      if selected == original.trim() {
        format!("{}{}{}", &full[..range.start], next, &full[range.end..])
      } else if full.trim() == original.trim() {
        next.to_string()
      } else {
        full.replacen(original, next, 1)
      }
    } else if full.trim() == original.trim() {
      next.to_string()
    } else {
      full.replacen(original, next, 1)
    };
    self.editor.update(cx, |state, cx| state.set_value(replaced, window, cx));
    self.dirty = true;
  }

  fn execute_template(
    &mut self,
    sql: String,
    overrides: Option<&BTreeMap<String, Vec<String>>>,
    new_tab: bool,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    match expand_sql_template(&sql, overrides) {
      Ok(result) => {
        let statements = result.statements.into_iter().map(|s| s.sql).collect::<Vec<_>>();
        if statements.is_empty() {
          return;
        }
        self.execute_statements(sql, statements, new_tab, window, cx);
      }
      Err(err) => {
        window.push_notification((NotificationType::Error, err), cx);
      }
    }
  }

  fn execute_statements(
    &mut self,
    sql: String,
    expanded: Vec<String>,
    new_tab: bool,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let Some(payload) = self.payload.clone() else {
      return;
    };
    let history_run_id = new_id();
    if let Some(ws) = workspace_for_id(self.window_id, cx).or_else(|| current_workspace(cx)) {
      ws.update(cx, |this, cx| {
        crate::persist::push_pending_run(
          &mut this.workspace.runs,
          QueryRun {
            id: history_run_id.clone(),
            sql: sql.clone(),
            connection_id: this.active_id.clone(),
            at: now_ms(),
            elapsed_ms: None,
            ok: false,
          },
        );
        this.persist_all_and_sync(cx);
        this.last_sql = sql.clone().into();
        this.rebuild_explorer(cx);
        this.rebuild_sql_tree(cx);
        cx.notify();
      });
    }
    let page_size = read_workspace_snapshot(self.window_id, cx)
      .map(|snapshot| snapshot.settings.page_size)
      .unwrap_or(100);
    let runtime = self.runtime.clone();
    let schema = self.query_schema(cx);
    for (index, stmt) in expanded.into_iter().enumerate() {
      let run_id = if index == 0 {
        Some(history_run_id.clone())
      } else {
        None
      };
      if !new_tab && index == 0 && !self.results.is_empty() {
        let active = self.active_result.min(self.results.len() - 1);
        self.results[active].update(cx, |panel, cx| {
          panel.set_history_run_id(run_id.clone());
          panel.rerun(stmt, schema.clone(), cx);
        });
      } else {
        let panel = cx.new(|cx| {
          ResultPanel::new_sql(
            stmt,
            payload.clone(),
            schema.clone(),
            page_size,
            runtime.clone(),
            run_id,
            window,
            cx,
          )
        });
        self.results.push(panel);
        self.active_result = self.results.len() - 1;
      }
    }
    cx.notify();
  }

  fn close_other_results(&mut self, keep: usize, cx: &mut Context<Self>) {
    if keep >= self.results.len() {
      return;
    }
    let kept = self.results[keep].clone();
    for (ix, panel) in self.results.iter().enumerate() {
      if ix != keep {
        panel.update(cx, |panel, cx| panel.cancel_query(cx));
      }
    }
    self.results = vec![kept];
    self.active_result = 0;
    cx.notify();
  }

  fn close_result(&mut self, ix: usize, cx: &mut Context<Self>) {
    if ix >= self.results.len() {
      return;
    }
    let panel = self.results.remove(ix);
    panel.update(cx, |panel, cx| panel.cancel_query(cx));
    if self.results.is_empty() {
      self.active_result = 0;
    } else if self.active_result > ix {
      self.active_result -= 1;
    } else if self.active_result >= self.results.len() {
      self.active_result = self.results.len() - 1;
    }
    cx.notify();
  }

  fn format_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let sql = self.editor.read(cx).value().to_string();
    let formatted = if self.formatter == "sqlfmt" {
      duckling_core::files::format_sql_sqlfmt(
        sql.clone(),
        Some(self.sqlfmt_path.clone()).filter(|s| !s.is_empty()),
        None,
        self.payload.as_ref().map(|p| p.dialect.clone()),
      )
      .unwrap_or_else(|_| duckling_core::files::format_sql(&sql))
    } else {
      duckling_core::files::format_sql(&sql)
    };
    self.editor.update(cx, |state, cx| state.set_value(formatted, window, cx));
  }

  fn explain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let dialect = self
      .payload
      .as_ref()
      .map(|p| p.dialect.clone())
      .unwrap_or_else(|| "duckdb".into());
    let sql = build_explain_sql(&self.current_sql(cx), &dialect, false);
    self.editor.update(cx, |state, cx| state.set_value(sql, window, cx));
    self.run(window, cx);
  }

  fn cancel(&mut self, cx: &mut Context<Self>) {
    self.request_id = self.request_id.wrapping_add(1);
    self.task = None;
    for panel in &self.results {
      panel.update(cx, |panel, cx| panel.cancel_query(cx));
    }
    cancel_window_requests(self.window_id, &self.runtime, cx);
    cx.notify();
  }

  fn dialect(&self) -> String {
    self
      .payload
      .as_ref()
      .map(|payload| payload.dialect.clone())
      .unwrap_or_else(|| "duckdb".into())
  }

  fn query_schema(&self, cx: &App) -> Option<String> {
    let dialect = self.dialect();
    let schema = self.resolved_schema(cx);
    crate::editor_session::query_schema_for_dialect(&dialect, schema.as_deref())
  }

  fn session_tree(&self, cx: &App) -> Option<connector::utils::TreeNode> {
    let snapshot = read_workspace_snapshot(self.window_id, cx)?;
    let conn_id = self.payload.as_ref().and_then(|payload| payload.connection_id.as_deref());
    if conn_id.is_some() && snapshot.active_id.as_deref() != conn_id {
      return None;
    }
    snapshot.schema_tree
  }

  fn resolved_database(&self, cx: &App) -> Option<String> {
    self
      .payload
      .as_ref()
      .and_then(|payload| payload.database.clone())
      .map(|value| value.trim().to_string())
      .filter(|value| !value.is_empty())
      .or_else(|| {
        let dialect = self.dialect();
        if !crate::editor_session::dialect_shows_database(&dialect) {
          return None;
        }
        crate::editor_session::list_editor_databases(self.session_tree(cx).as_ref(), None)
          .into_iter()
          .next()
      })
  }

  fn resolved_schema(&self, cx: &App) -> Option<String> {
    if let Some(schema) = self
      .session_schema
      .as_ref()
      .map(|value| value.trim().to_string())
      .filter(|value| !value.is_empty())
    {
      return Some(schema);
    }
    let dialect = self.dialect();
    if !crate::editor_session::dialect_shows_schema(&dialect) {
      return None;
    }
    let database = self.resolved_database(cx);
    let tree = self.session_tree(cx);
    let schemas = crate::editor_session::list_editor_schemas(
      tree.as_ref(),
      &dialect,
      database.as_deref(),
    );
    crate::editor_session::default_editor_schema(&schemas)
  }

  fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let sql = self.editor.read(cx).value().to_string();
    let cursor = self.editor.read(cx).selected_range().end;
    let write_result = if let Some(path) = &self.file_path {
      duckling_core::files::write_text_file(path, sql.clone())
    } else {
      duckling_core::files::write_scratch_sql(&self.runtime.engine.data_dir, &self.scratch_id, sql.clone()).map(|_| ())
    };
    if let Err(err) = write_result {
      self.dirty = true;
      self.scratch_save_error = Some(err.clone());
      window.push_notification(
        (
          NotificationType::Error,
          rust_i18n::t!("app.scratch_save_failed", error = err).to_string(),
        ),
        cx,
      );
      cx.notify();
      return;
    }
    self.saved_sql = sql;
    self.scratch_save_error = None;
    if let Some(ws) = workspace_for_id(self.window_id, cx).or_else(|| current_workspace(cx)) {
      ws.update(cx, |this, cx| {
        this.editor_views.cursors.insert(self.scratch_id.clone(), cursor);
        this.workspace.last_scratch_id = Some(self.scratch_id.clone());
        this.persist_all_and_sync(cx);
        this.rebuild_explorer(cx);
        this.rebuild_sql_tree(cx);
      });
    }
    self.dirty = false;
    window.push_notification(
      (
        NotificationType::Info,
        rust_i18n::t!("app.sql_saved").to_string(),
      ),
      cx,
    );
  }

  fn bookmark(&mut self, cx: &mut Context<Self>) {
    let sql = self.editor.read(cx).value().to_string();
    let title = sql_preview(&sql, 40);
    if let Some(ws) = workspace_for_id(self.window_id, cx).or_else(|| current_workspace(cx)) {
      ws.update(cx, |this, cx| {
        this.workspace.bookmarks.push(SqlBookmark {
          id: new_id(),
          title,
          sql,
          connection_id: this.active_id.clone(),
        });
        this.persist_all_and_sync(cx);
        this.rebuild_explorer(cx);
        this.rebuild_sql_tree(cx);
        cx.notify();
      });
    }
  }

  fn insert_vars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let sql = self.editor.read(cx).value().to_string();
    if let Ok(info) = analyze_sql_template(&sql) {
      if !info.placeholders.is_empty() {
        let mut block = String::from("/*\n@vars\n");
        for p in info.placeholders {
          block.push_str(&format!("{p}:\n  - \n"));
        }
        block.push_str("*/\n");
        let next = format!("{block}{sql}");
        self.editor.update(cx, |state, cx| state.set_value(next, window, cx));
      }
    }
  }

  fn preview_cte(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.payload.is_none() {
      window.push_notification(
        (
          NotificationType::Warning,
          rust_i18n::t!("app.select_connection").to_string(),
        ),
        cx,
      );
      return;
    }
    let sql = self.editor.read(cx).value().to_string();
    let range = self.editor.read(cx).selected_range();
    let selected = if range.start != range.end {
      sql.get(range.start..range.end).map(|s| s.to_string())
    } else {
      None
    };
    let dialect = self.dialect();
    let Some(preview) = resolve_cte_preview(&sql, range.end, selected.as_deref(), &dialect) else {
      window.push_notification(
        (
          NotificationType::Warning,
          rust_i18n::t!("app.no_cte").to_string(),
        ),
        cx,
      );
      return;
    };
    match analyze_sql_template(&preview.sql) {
      Ok(info) if info.has_template && !info.missing.is_empty() => {
        self.prompt_missing_vars(preview.sql, info, false, window, cx);
      }
      Ok(info) if info.has_template => {
        self.execute_template(preview.sql, None, false, window, cx);
      }
      _ => self.execute_statements(preview.sql.clone(), vec![preview.sql], false, window, cx),
    }
  }
}

impl EventEmitter<PanelEvent> for SqlPanel {}
impl Focusable for SqlPanel {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus.clone()
  }
}
impl BasePanel for SqlPanel {
  fn panel_name(&self) -> &'static str {
    "SqlPanel"
  }

  fn dump(&self, cx: &App) -> PanelState {
    let mut state = PanelState::new("SqlPanel");
    state.info = PanelInfo::Panel(json!({
      "sql": self.editor.read(cx).value().to_string(),
      "file_path": self.file_path,
      "scratch_id": self.scratch_id,
      "payload": self.payload.as_ref().map(payload_public),
      "schema": self.session_schema,
      "database": self.payload.as_ref().and_then(|payload| payload.database.clone()),
    }));
    state
  }
}
impl Panel for SqlPanel {
  fn inner_padding(&self, _: &App) -> bool {
    false
  }

  fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let name = if let Some(path) = &self.file_path {
      std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string()
    } else {
      let sql = self.editor.read(cx).value().to_string();
      let first = sql
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .chars()
        .take(32)
        .collect::<String>();
      if first.is_empty() {
        rust_i18n::t!("app.scratch").to_string()
      } else {
        first
      }
    };
    if self.dirty {
      format!("{name} · {}", rust_i18n::t!("app.unsaved"))
    } else {
      name
    }
  }
}
impl Render for SqlPanel {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    if let Some(err) = self.scratch_save_error.take() {
      window.push_notification(
        (
          NotificationType::Error,
          rust_i18n::t!("app.scratch_save_failed", error = err).to_string(),
        ),
        cx,
      );
    }
    v_flex()
      .size_full()
      .min_h_0()
      .track_focus(&self.focus)
      .key_context("SqlEditor")
      .on_action(cx.listener(|this, _: &RunSql, window, cx| this.run(window, cx)))
      .on_action(cx.listener(|this, _: &RunSqlNewTab, window, cx| this.run_new_tab(window, cx)))
      .on_action(cx.listener(|this, _: &BookmarkSql, _, cx| this.bookmark(cx)))
      .on_action(cx.listener(|this, _: &FormatSql, window, cx| this.format_sql(window, cx)))
      .on_action(cx.listener(|this, _: &ExplainSql, window, cx| this.explain(window, cx)))
      .on_action(cx.listener(|this, _: &CancelQuery, _, cx| this.cancel(cx)))
      .on_action(cx.listener(|this, _: &SaveSql, window, cx| this.save(window, cx)))
      .on_action(cx.listener(|this, _: &InsertVars, window, cx| this.insert_vars(window, cx)))
      .on_action(cx.listener(|this, _: &PreviewCte, window, cx| this.preview_cte(window, cx)))
      .child({
        let view = cx.entity().downgrade();
        let connections = read_workspace_snapshot(self.window_id, cx)
          .map(|snapshot| {
            snapshot
              .connections
              .iter()
              .map(|conn| {
                (
                  conn.id.clone(),
                  connection_label(conn),
                  conn.dialect.clone(),
                )
              })
              .collect::<Vec<_>>()
          })
          .unwrap_or_default();
        let session = self
          .payload
          .as_ref()
          .and_then(|payload| payload.path.clone().or(payload.host.clone()).or(payload.database.clone()))
          .map(|value| short_label(&value))
          .unwrap_or_else(|| rust_i18n::t!("app.select_connection").to_string());
        let dialect = self.dialect();
        let session_dialect = self
          .payload
          .as_ref()
          .map(|payload| payload.dialect.as_str())
          .unwrap_or("duckdb");
        let tree = self.session_tree(cx);
        let databases = if crate::editor_session::dialect_shows_database(&dialect) {
          crate::editor_session::list_editor_databases(
            tree.as_ref(),
            self.payload.as_ref().and_then(|payload| payload.database.as_deref()),
          )
        } else {
          Vec::new()
        };
        let selected_database = self.resolved_database(cx);
        let schemas = crate::editor_session::list_editor_schemas(
          tree.as_ref(),
          &dialect,
          selected_database.as_deref(),
        );
        let selected_schema = self.resolved_schema(cx);
        let show_database = crate::editor_session::dialect_shows_database(&dialect) && !databases.is_empty();
        let show_schema = crate::editor_session::dialect_shows_schema(&dialect)
          && (!schemas.is_empty() || selected_schema.is_some());
        Toolbar::new("sql-toolbar")
          .child(
            Button::new("run-sql")
              .primary()
              .icon(IconName::Play)
              .tooltip(rust_i18n::t!("app.run").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.run(window, cx))),
          )
          .child(
            Button::new("run-sql-new")
              .ghost()
              .icon(IconName::Plus)
              .tooltip(rust_i18n::t!("app.run_new_tab").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.run_new_tab(window, cx))),
          )
          .child(
            Button::new("cancel-sql")
              .ghost()
              .icon(IconName::Ban)
              .tooltip(rust_i18n::t!("app.cancel").to_string())
              .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
          )
          .child(
            Button::new("split-sql")
              .ghost()
              .icon(IconName::Dash)
              .tooltip(if self.split {
                rust_i18n::t!("app.split_on").to_string()
              } else {
                rust_i18n::t!("app.split_off").to_string()
              })
              .on_click(cx.listener(|this, _, _, cx| {
                this.split = !this.split;
                cx.notify();
              })),
          )
          .child(
            Button::new("format-sql")
              .ghost()
              .icon(IconName::Replace)
              .tooltip(rust_i18n::t!("app.format").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.format_sql(window, cx))),
          )
          .child(
            Button::new("explain-sql")
              .ghost()
              .icon(IconName::Search)
              .tooltip(rust_i18n::t!("app.explain").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.explain(window, cx))),
          )
          .child(
            Button::new("vars-sql")
              .ghost()
              .icon(IconName::Asterisk)
              .tooltip(rust_i18n::t!("app.insert_vars").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.insert_vars(window, cx))),
          )
          .child(
            Button::new("preview-cte")
              .ghost()
              .icon(IconName::Eye)
              .tooltip(rust_i18n::t!("app.preview_cte").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.preview_cte(window, cx))),
          )
          .child(
            Button::new("bookmark-sql")
              .ghost()
              .icon(IconName::BookOpen)
              .tooltip(rust_i18n::t!("app.bookmark").to_string())
              .on_click(cx.listener(|this, _, _, cx| this.bookmark(cx))),
          )
          .child(
            Button::new("save-sql")
              .ghost()
              .icon(IconName::File)
              .tooltip(rust_i18n::t!("app.save").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
          )
          .content(div().flex_1())
          .content(
            Button::new("sql-session")
              .ghost()
              .icon(crate::dialect_icons::connection_icon(session_dialect))
              .label(session)
              .dropdown_menu({
                let view = view.clone();
                move |menu, _, _| {
                  let mut menu = menu.label(rust_i18n::t!("app.session").to_string());
                  for (id, label, dialect) in &connections {
                    let view = view.clone();
                    let id = id.clone();
                    menu = menu.item(
                      PopupMenuItem::new(label.clone())
                        .icon(crate::dialect_icons::connection_icon(dialect))
                        .on_click({
                      let view = view.clone();
                      let id = id.clone();
                      move |_, _, cx| {
                        if let Some(ws) = current_workspace(cx) {
                          let payload = crate::workspace::current_workspace_snapshot(cx).and_then(|snapshot| {
                            snapshot
                              .connections
                              .iter()
                              .find(|c| c.id == id)
                              .map(|c| c.payload())
                          });
                          ws.update(cx, |this, cx| this.set_active_connection(id.clone(), cx));
                          if let (Some(panel), Some(payload)) = (view.upgrade(), payload) {
                            panel.update(cx, |this, cx| {
                              this.payload = Some(payload);
                              this.session_schema = None;
                              cx.notify();
                            });
                          }
                        }
                      }
                    }),
                    );
                  }
                  menu
                }
              }),
          )
          .when(show_database, |toolbar| {
            let view = view.clone();
            let databases = databases.clone();
            let label = selected_database
              .clone()
              .unwrap_or_else(|| rust_i18n::t!("app.database").to_string());
            toolbar.content(
              Button::new("sql-database")
                .ghost()
                .label(label)
                .dropdown_menu({
                  let view = view.clone();
                  move |menu, _, _| {
                    let mut menu = menu.label(rust_i18n::t!("app.database").to_string());
                    for name in &databases {
                      let view = view.clone();
                      let name = name.clone();
                      menu = menu.item(PopupMenuItem::new(name.clone()).on_click({
                        let view = view.clone();
                        let name = name.clone();
                        move |_, _, cx| {
                          if let Some(panel) = view.upgrade() {
                            panel.update(cx, |this, cx| {
                              if let Some(payload) = this.payload.as_mut() {
                                payload.database = Some(name.clone());
                              }
                              this.session_schema = None;
                              cx.notify();
                            });
                          }
                        }
                      }));
                    }
                    menu
                  }
                }),
            )
          })
          .when(show_schema, |toolbar| {
            let view = view.clone();
            let schemas = schemas.clone();
            let label = selected_schema
              .clone()
              .unwrap_or_else(|| rust_i18n::t!("app.schema").to_string());
            toolbar.content(
              Button::new("sql-schema")
                .ghost()
                .label(label)
                .dropdown_menu({
                  let view = view.clone();
                  move |menu, _, _| {
                    let mut menu = menu.label(rust_i18n::t!("app.schema").to_string());
                    for name in &schemas {
                      let view = view.clone();
                      let name = name.clone();
                      menu = menu.item(PopupMenuItem::new(name.clone()).on_click({
                        let view = view.clone();
                        let name = name.clone();
                        move |_, _, cx| {
                          if let Some(panel) = view.upgrade() {
                            panel.update(cx, |this, cx| {
                              this.session_schema = Some(name.clone());
                              cx.notify();
                            });
                          }
                        }
                      }));
                    }
                    menu
                  }
                }),
            )
          })
      })
      .child(self.render_sql_body(cx))
  }
}

impl SqlPanel {
  fn render_sql_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
    let editor = div()
      .size_full()
      .min_h_0()
      .child(Editor::new(&self.editor).h_full());
    if self.results.is_empty() {
      return div().flex_1().min_h_0().child(editor).into_any_element();
    }
    let active = self.active_result.min(self.results.len() - 1);
    let pid = cx.entity_id();
    let view = cx.entity().downgrade();
    let tabs = TabBar::new(SharedString::from(format!("sql-result-tabs-{pid}")))
      .small()
      .w_full()
      .selected_index(active)
      .children(self.results.iter().enumerate().map(|(ix, panel)| {
        let title = panel.read(cx).title.clone();
        let close_view = view.clone();
        Tab::new().label(title).suffix(
          Button::new(SharedString::from(format!("close-sql-result-tab-{pid}-{ix}")))
            .icon(IconName::Close)
            .accessibility_label(rust_i18n::t!("app.close_tab").to_string())
            .xsmall()
            .custom(
              ButtonCustomVariant::new(cx)
                .foreground(cx.theme().secondary_foreground)
                .hover(*cx.theme().tokens.secondary_hover)
                .active(*cx.theme().tokens.secondary_active),
            )
            .tab_stop(false)
            .on_click(move |_, _, cx| {
              cx.stop_propagation();
              _ = close_view.update(cx, |this, cx| this.close_result(ix, cx));
            }),
        )
      }))
      .on_click({
        let view = view.clone();
        move |ix, _, cx| {
          _ = view.update(cx, |this, cx| {
            this.active_result = *ix;
            cx.notify();
          });
        }
      })
      .context_menu({
        let view = view.clone();
        move |ix, menu, _, _| {
          let close_view = view.clone();
          let others_view = view.clone();
          menu
            .item(PopupMenuItem::new(rust_i18n::t!("app.close").to_string()).on_click(move |_, _, cx| {
              _ = close_view.update(cx, |this, cx| this.close_result(ix, cx));
            }))
            .item(PopupMenuItem::new(rust_i18n::t!("app.close_other").to_string()).on_click(move |_, _, cx| {
              _ = others_view.update(cx, |this, cx| this.close_other_results(ix, cx));
            }))
        }
      });
    let result = self.results[active].clone();
    v_flex()
      .flex_1()
      .min_h_0()
      .size_full()
      .child(div().flex_1().min_h_0().child(editor))
      .child(
        v_flex()
          .h(px(280.))
          .min_h_0()
          .border_t_1()
          .border_color(cx.theme().border)
          .child(tabs)
          .child(div().flex_1().min_h_0().child(result)),
      )
      .into_any_element()
  }
}
