use duckling_core::payload::DialectPayload;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::table::{DataTable, TableEvent, TableState};
use gpui_kit::component::toolbar::Toolbar;
use gpui_kit::component::{v_flex, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::json;

use crate::actions::{CopyCsv, CopyHtml, CopyJson, CopyMarkdown, CopyText, CopyTsv};
use crate::copy::{format_rows, CopyFormat};
use crate::grid::{maps_to_matrix, GridDelegate};
use crate::model::{GridData, LoadState};
use crate::runtime::Runtime;
use super::helpers::*;
use super::{current_workspace, workspace_for_id};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetadataKind {
  Schema,
  Columns,
  Files,
  Find,
}

impl MetadataKind {
  pub fn as_str(&self) -> &'static str {
    match self {
      Self::Schema => "schema",
      Self::Columns => "columns",
      Self::Files => "files",
      Self::Find => "find",
    }
  }

  pub fn parse(value: &str) -> Self {
    match value {
      "columns" => Self::Columns,
      "files" => Self::Files,
      "find" => Self::Find,
      _ => Self::Schema,
    }
  }

  fn opens_rows(&self) -> bool {
    !matches!(self, Self::Columns)
  }
}

pub struct MetadataPanel {
  focus: FocusHandle,
  title: SharedString,
  kind: MetadataKind,
  target: String,
  find_value: String,
  payload: DialectPayload,
  runtime: Runtime,
  data: GridData,
  state: LoadState,
  table: Entity<TableState<GridDelegate>>,
  filter_input: Entity<InputState>,
  find_input: Entity<InputState>,
  window_id: WindowId,
  pending_open_row: Option<usize>,
  _subscriptions: Vec<Subscription>,
}

impl MetadataPanel {
  pub(in crate::workspace) fn new(
    kind: MetadataKind,
    title: String,
    target: String,
    find_value: String,
    payload: DialectPayload,
    runtime: Runtime,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let data = GridData::with_defaults(500, String::new(), false);
    let table = cx.new(|cx| {
      let mut delegate = GridDelegate::new(data.clone(), payload.dialect.clone());
      delegate.copy_menu_only();
      TableState::new(delegate, window, cx)
        .cell_selectable(true)
        .row_header(false)
        .col_movable(false)
        .col_resizable(true)
    });
    let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(rust_i18n::t!("app.filter")));
    let find_input = cx.new(|cx| {
      if find_value.is_empty() {
        InputState::new(window, cx).placeholder(rust_i18n::t!("app.search"))
      } else {
        InputState::new(window, cx).default_value(find_value.clone())
      }
    });
    let mut panel = Self {
      focus: cx.focus_handle().tab_stop(true),
      title: title.into(),
      kind,
      target,
      find_value,
      payload,
      runtime,
      data,
      state: LoadState::Idle,
      table,
      filter_input,
      find_input,
      window_id: window.window_handle().window_id(),
      pending_open_row: None,
      _subscriptions: Vec::new(),
    };
    panel.bind(cx);
    panel.reload(cx);
    panel
  }

  fn bind(&mut self, cx: &mut Context<Self>) {
    self._subscriptions.push(cx.subscribe(&self.filter_input, |this, _, event, cx| {
      if matches!(event, InputEvent::Change | InputEvent::PressEnter { .. }) {
        this.data.filter = this.filter_input.read(cx).value().to_string();
        this.sync_table(cx);
        cx.notify();
      }
    }));
    self._subscriptions.push(cx.subscribe(&self.find_input, |this, _, event, cx| {
      if matches!(event, InputEvent::PressEnter { .. }) {
        this.find_value = this.find_input.read(cx).value().to_string();
        this.reload(cx);
      }
    }));
    self._subscriptions.push(cx.subscribe(&self.table, |this, _, event: &TableEvent, cx| {
      if !this.kind.opens_rows() {
        return;
      }
      match event {
        TableEvent::DoubleClickedRow(row) | TableEvent::DoubleClickedCell(row, _) => {
          this.pending_open_row = Some(*row);
          cx.notify();
        }
        _ => {}
      }
    }));
  }

  fn selected_row_data(&self, cx: &App) -> Option<serde_json::Map<String, serde_json::Value>> {
    let table = self.table.read(cx);
    let row_ix = table.selected_row().or_else(|| table.selected_cell().map(|(row, _)| row))?;
    self.data.filtered_rows().get(row_ix).map(|row| (*row).clone())
  }

  fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some(row) = self.selected_row_data(cx) else {
      return;
    };
    self.open_row_data(&row, window, cx);
  }

  fn open_row_data(
    &mut self,
    row: &serde_json::Map<String, serde_json::Value>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let schema = if self.kind == MetadataKind::Schema {
      Some(self.target.as_str())
    } else {
      None
    };
    let Some(target) = crate::folder_ops::resolve_open_target(row, schema) else {
      return;
    };
    let conn_id = self.payload.connection_id.clone();
    defer_workspace(self.window_id, cx, move |ws, cx| {
      if let Some(conn_id) = conn_id {
        ws.activate_explorer_connection(&conn_id, cx);
      }
    });
    if let Some(ws) = workspace_for_id(self.window_id, cx).or_else(|| current_workspace(cx)) {
      ws.update(cx, |this, cx| this.open_table(target, window, cx));
    }
  }

  fn reload(&mut self, cx: &mut Context<Self>) {
    if self.kind == MetadataKind::Find {
      self.find_value = self.find_input.read(cx).value().to_string();
      if self.find_value.trim().is_empty() {
        self.state = LoadState::Loaded;
        self.data.rows.clear();
        self.data.columns.clear();
        self.sync_table(cx);
        cx.notify();
        return;
      }
      if !crate::capabilities::can_find(&self.payload.dialect) {
        self.state = LoadState::Failed(rust_i18n::t!("app.find_unsupported").to_string());
        cx.notify();
        return;
      }
    }
    if self.kind == MetadataKind::Files && !crate::capabilities::can_list_files(&self.payload.dialect) {
      self.state = LoadState::Failed(rust_i18n::t!("app.list_files_unsupported").to_string());
      cx.notify();
      return;
    }
    self.state = LoadState::Loading;
    cx.notify();
    let runtime = self.runtime.clone();
    let payload = self.payload.clone();
    let kind = self.kind.clone();
    let target = self.target.clone();
    let find_value = self.find_value.clone();
    cx.spawn(async move |this, cx| {
      let result = cx
        .background_spawn(async move {
          match kind {
            MetadataKind::Schema => {
              let dialect = payload.dialect.clone();
              match runtime.block_on(runtime.engine.show_schema(&target, payload.clone())) {
                Ok(resp) if resp.code == 0 => Ok(resp),
                _ => {
                  let sql = crate::sql::show_schema_sql(&target, &dialect);
                  runtime.block_on(runtime.engine.query(sql, 10_000, 0, payload, None, None))
                }
              }
            }
            MetadataKind::Columns => {
              let dialect = payload.dialect.clone();
              let schema = crate::editor_session::schema_from_table_path(&payload.dialect, &target);
              match runtime.block_on(runtime.engine.show_column(schema.as_deref(), &target, payload.clone())) {
                Ok(resp) if resp.code == 0 => Ok(resp),
                _ => {
                  let table = crate::file_read::rewrite_table_expr(&target, &dialect, &crate::file_read::CsvReadParams::default());
                  let sql = crate::sql::show_columns_sql(&table, &dialect);
                  runtime.block_on(runtime.engine.query(sql, 10_000, 0, payload, schema, None))
                }
              }
            }
            MetadataKind::Files => runtime.block_on(runtime.engine.list_files(&target, payload)),
            MetadataKind::Find => runtime.block_on(runtime.engine.find(&find_value, &target, payload)),
          }
        })
        .await;
      _ = this.update(cx, |this, cx| {
        match result.and_then(|resp| {
          if resp.code != 0 {
            Err(resp.message)
          } else {
            resp.to_preview_rows().map(|(cols, rows)| (resp.total, cols, rows))
          }
        }) {
          Ok((total, cols, rows)) => {
            this.data.columns = cols;
            this.data.rows = rows;
            this.data.total = total.max(this.data.rows.len());
            this.state = LoadState::Loaded;
            this.sync_table(cx);
          }
          Err(err) => this.state = LoadState::Failed(err),
        }
        cx.notify();
      });
    })
    .detach();
  }

  fn sync_table(&mut self, cx: &mut Context<Self>) {
    self.table.update(cx, |table, cx| {
      table.delegate_mut().replace_data(self.data.clone());
      table.delegate_mut().clear_selection();
      table.refresh(cx);
      cx.notify();
    });
  }

  fn copy(&self, format: CopyFormat, cx: &App) {
    let table = self.table.read(cx);
    if let Some((cols, matrix)) = table.delegate().selected_copy() {
      let text = format_rows(&cols, &matrix, format, true);
      cx.write_to_clipboard(ClipboardItem::new_string(text));
      return;
    }
    let cols: Vec<String> = self.data.visible_columns().into_iter().map(|c| c.name).collect();
    let rows: Vec<_> = self.data.filtered_rows().into_iter().cloned().collect();
    let matrix = maps_to_matrix(&cols, &rows);
    let text = format_rows(&cols, &matrix, format, true);
    cx.write_to_clipboard(ClipboardItem::new_string(text));
  }
}

impl EventEmitter<PanelEvent> for MetadataPanel {}
impl Focusable for MetadataPanel {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus.clone()
  }
}
impl BasePanel for MetadataPanel {
  fn panel_name(&self) -> &'static str {
    "MetadataPanel"
  }

  fn dump(&self, _: &App) -> PanelState {
    let mut state = PanelState::new("MetadataPanel");
    state.info = PanelInfo::Panel(json!({
      "title": self.title.to_string(),
      "kind": self.kind.as_str(),
      "target": self.target,
      "find_value": self.find_value,
      "payload": payload_public(&self.payload),
    }));
    state
  }
}
impl Panel for MetadataPanel {
  fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    self.title.clone()
  }

  fn inner_padding(&self, _: &App) -> bool {
    false
  }
}
impl Render for MetadataPanel {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    if let Some(row_ix) = self.pending_open_row.take() {
      if let Some(row) = self.data.filtered_rows().get(row_ix).map(|row| (*row).clone()) {
        self.open_row_data(&row, window, cx);
      }
    }
    let pid = cx.entity_id();
    v_flex()
      .size_full()
      .min_h_0()
      .min_w_0()
      .track_focus(&self.focus)
      .key_context("ResultGrid")
      .on_action(cx.listener(|this, _: &CopyCsv, _, cx| this.copy(CopyFormat::Csv, cx)))
      .on_action(cx.listener(|this, _: &CopyTsv, _, cx| this.copy(CopyFormat::Tsv, cx)))
      .on_action(cx.listener(|this, _: &CopyMarkdown, _, cx| this.copy(CopyFormat::Markdown, cx)))
      .on_action(cx.listener(|this, _: &CopyJson, _, cx| this.copy(CopyFormat::Json, cx)))
      .on_action(cx.listener(|this, _: &CopyHtml, _, cx| this.copy(CopyFormat::Html, cx)))
      .on_action(cx.listener(|this, _: &CopyText, _, cx| this.copy(CopyFormat::Text, cx)))
      .child(
        Toolbar::new(("metadata-toolbar", pid))
          .when(self.kind == MetadataKind::Find, |toolbar| {
            toolbar.content(div().w_64().child(Input::new(&self.find_input).small()))
          })
          .content(div().w_64().child(Input::new(&self.filter_input).small()))
          .child(
            Button::new(("metadata-refresh", pid))
              .ghost()
              .icon(IconName::RotateCw)
              .tooltip(rust_i18n::t!("app.refresh").to_string())
              .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
          )
          .when(self.kind.opens_rows(), |toolbar| {
            toolbar.child(
              Button::new(("metadata-open", pid))
                .ghost()
                .icon(IconName::Inbox)
                .tooltip(rust_i18n::t!("app.open_table").to_string())
                .on_click(cx.listener(|this, _, window, cx| this.open_selected(window, cx))),
            )
          }),
      )
      .child(match &self.state {
        LoadState::Loading => div()
          .flex_1()
          .items_center()
          .justify_center()
          .child(Empty::new().header(EmptyHeader::new().title(EmptyTitle::new().child(rust_i18n::t!("app.loading").to_string()))))
          .into_any_element(),
        LoadState::Failed(err) => div()
          .flex_1()
          .p_4()
          .child(
            Empty::new().header(
              EmptyHeader::new()
                .title(EmptyTitle::new().child(rust_i18n::t!("app.query_failed").to_string()))
                .description(EmptyDescription::new().child(err.clone())),
            ),
          )
          .into_any_element(),
        LoadState::Loaded if self.table.read(cx).delegate().visible_row_count(cx) == 0 => div()
          .flex_1()
          .items_center()
          .justify_center()
          .child(Empty::new().header(EmptyHeader::new().title(EmptyTitle::new().child(rust_i18n::t!("app.no_rows").to_string()))))
          .into_any_element(),
        _ => div()
          .flex_1()
          .min_h_0()
          .min_w_0()
          .child(DataTable::new(&self.table).small().stripe(true).bordered(false))
          .into_any_element(),
      })
  }
}
