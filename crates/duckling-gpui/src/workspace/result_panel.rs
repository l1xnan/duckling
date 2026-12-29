use std::time::Duration;

use duckling_core::payload::DialectPayload;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::chart::BarChart;
use gpui_kit::component::description_list::DescriptionList;
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::dock::{
  BasePanel,
  Panel, PanelEvent, PanelInfo, PanelState,
};
use gpui_kit::component::empty::{
  Empty, EmptyDescription, EmptyHeader, EmptyTitle,
};
use gpui_kit::component::form::{field, Form};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenuItem};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::pagination::Pagination;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::table::{DataTable, TableEvent, TableState};
use gpui_kit::component::toolbar::Toolbar;
use gpui_kit::component::{
  h_flex, v_flex, ActiveTheme as _, IconName, IndexPath, Placement, Selectable as _, Sizable as _,
  WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{json, Map, Value};

use crate::actions::*;
use crate::analysis::{
  crosstab_sql, distinct_values_sql, numeric_stats, pivot_sql, profile_from_query_rows, profile_from_sql,
  profile_from_table, Agg, ColumnProfile, COLUMN_CARDINALITY_WARN,
};
use crate::copy::{format_rows, CopyFormat};
use crate::grid::{maps_to_matrix, menu_column_name, GridDelegate};
use crate::grid_layout::{format_record_json, format_selection_stats, PinSide};
use crate::model::{GridData, LoadState};
use crate::runtime::Runtime;
use super::helpers::*;
use super::{
  current_workspace, read_workspace_snapshot, register_window_request_id,
  unregister_window_request_id, workspace_for_id, workspace_snapshot_for_window,
};

#[derive(Clone)]
struct ChartPoint {
  label: String,
  value: f64,
}

pub struct ResultPanel {
  focus: FocusHandle,
  pub(in crate::workspace) title: SharedString,
  table_name: Option<String>,
  row_count: Option<usize>,
  payload: DialectPayload,
  schema: Option<String>,
  runtime: Runtime,
  data: GridData,
  state: LoadState,
  table: Entity<TableState<GridDelegate>>,
  filter_input: Entity<InputState>,
  where_input: Entity<InputState>,
  order_input: Entity<InputState>,
  sync_order_input: bool,
  requests: crate::query_request::QueryRequestTracker,
  register_retries: u8,
  history_run_id: Option<String>,
  task: Option<Task<()>>,
  export_request_id: Option<String>,
  window_id: WindowId,
  _subscriptions: Vec<Subscription>,
}

fn show_profile_sheet(profile: ColumnProfile, window: &mut Window, cx: &mut App) {
  let points: Vec<ChartPoint> = profile
    .distribution
    .iter()
    .take(12)
    .map(|(label, count)| ChartPoint {
      label: label.clone(),
      value: *count as f64,
    })
    .collect();
  window.open_sheet_at(Placement::Right, cx, move |sheet, _, cx| {
    let profile = profile.clone();
    let points = points.clone();
    sheet
      .title(format!("{} · {}", rust_i18n::t!("app.profile"), profile.name))
      .size(px(420.))
      .child(
        v_flex()
          .gap_3()
          .p_3()
          .child(
            DescriptionList::horizontal()
              .columns(1)
              .item(rust_i18n::t!("app.total").to_string(), profile.total.to_string(), 1)
              .item(rust_i18n::t!("app.nulls").to_string(), profile.nulls.to_string(), 1)
              .item(
                rust_i18n::t!("app.distinct").to_string(),
                profile.distinct.to_string(),
                1,
              )
              .item(
                rust_i18n::t!("app.min").to_string(),
                profile.min.clone().unwrap_or_else(|| "—".into()),
                1,
              )
              .item(
                rust_i18n::t!("app.max").to_string(),
                profile.max.clone().unwrap_or_else(|| "—".into()),
                1,
              ),
          )
          .child(
            div()
              .h(px(180.))
              .child(BarChart::new(points).band(|d| d.label.clone()).value(|d| d.value)),
          )
          .children(profile.distribution.iter().take(20).map(|(v, c)| {
            h_flex()
              .justify_between()
              .gap_2()
              .child(div().text_sm().child(v.clone()))
              .child(
                div()
                  .text_sm()
                  .text_color(cx.theme().muted_foreground)
                  .child(c.to_string()),
              )
          })),
      )
  });
}

impl ResultPanel {
  pub(in crate::workspace) fn new_table(
    table: String,
    payload: DialectPayload,
    page_size: usize,
    runtime: Runtime,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let snapshot = workspace_snapshot_for_window(window, cx);
    let csv = snapshot
      .as_ref()
      .map(|snapshot| snapshot.settings.csv.clone())
      .unwrap_or_default();
    let table_expr = crate::file_read::rewrite_table_expr(&table, &payload.dialect, &csv);
    let sql = format!(
      "select * from {}",
      crate::sql::quote_table_expr(&table_expr, &payload.dialect)
    );
    let beautify = snapshot
      .map(|snapshot| snapshot.settings.default_beautify)
      .unwrap_or(true);
    let data = GridData::with_defaults(page_size, sql.clone(), beautify);
    let table_state = cx.new(|cx| {
      TableState::new(GridDelegate::new(data.clone(), payload.dialect.clone()), window, cx)
        .cell_selectable(true)
        .row_header(false)
        .col_movable(false)
        .col_resizable(true)
    });
    let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(rust_i18n::t!("app.filter")));
    let where_input = cx.new(|cx| InputState::new(window, cx).placeholder("id > 1"));
    let order_input = cx.new(|cx| InputState::new(window, cx).placeholder("id DESC"));
    let mut panel = Self {
      focus: cx.focus_handle().tab_stop(true),
      title: crate::tab_title::table_tab_title(&table).into(),
      table_name: Some(table.clone()),
      row_count: None,
      schema: crate::editor_session::schema_from_table_path(&payload.dialect, &table),
      payload,
      runtime,
      data,
      state: LoadState::Idle,
      table: table_state,
      filter_input,
      where_input,
      order_input,
      sync_order_input: false,
      requests: crate::query_request::QueryRequestTracker::default(),
      register_retries: 0,
      history_run_id: None,
      task: None,
      export_request_id: None,
      window_id: window.window_handle().window_id(),
      _subscriptions: Vec::new(),
    };
    panel.bind_table_menu(cx);
    panel.bind_clause_inputs(cx);
    panel.reload(cx);
    remember_open_table(&panel.payload, &table, cx.weak_entity(), window, cx);
    panel
  }

  pub(in crate::workspace) fn restored(
    title: String,
    table_name: Option<String>,
    sql: String,
    payload: Option<DialectPayload>,
    schema: Option<String>,
    page_size: usize,
    runtime: Runtime,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let beautify = workspace_snapshot_for_window(window, cx)
      .map(|snapshot| snapshot.settings.default_beautify)
      .unwrap_or(true);
    let data = GridData::with_defaults(page_size, sql.clone(), beautify);
    let payload = payload.unwrap_or_default();
    let schema = schema.or_else(|| {
      table_name
        .as_deref()
        .and_then(|table| crate::editor_session::schema_from_table_path(&payload.dialect, table))
    });
    let table_state = cx.new(|cx| {
      TableState::new(GridDelegate::new(data.clone(), payload.dialect.clone()), window, cx)
        .cell_selectable(true)
        .row_header(false)
        .col_movable(false)
        .col_resizable(true)
    });
    let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(rust_i18n::t!("app.filter")));
    let where_input = cx.new(|cx| InputState::new(window, cx).placeholder("id > 1"));
    let order_input = cx.new(|cx| InputState::new(window, cx).placeholder("id DESC"));
    let mut panel = Self {
      focus: cx.focus_handle().tab_stop(true),
      title: table_name
        .as_deref()
        .map(crate::tab_title::table_tab_title)
        .unwrap_or(title)
        .into(),
      table_name,
      row_count: None,
      payload,
      schema,
      runtime,
      data,
      state: LoadState::Idle,
      table: table_state,
      filter_input,
      where_input,
      order_input,
      sync_order_input: false,
      requests: crate::query_request::QueryRequestTracker::default(),
      register_retries: 0,
      history_run_id: None,
      task: None,
      export_request_id: None,
      window_id: window.window_handle().window_id(),
      _subscriptions: Vec::new(),
    };
    panel.bind_table_menu(cx);
    panel.bind_clause_inputs(cx);
    if panel.payload.connection_id.is_none()
      && panel.payload.path.is_none()
      && panel.payload.host.is_none()
    {
      panel.state = LoadState::Failed(rust_i18n::t!("app.result_unavailable").to_string());
    } else {
      panel.reload(cx);
    }
    if let Some(table) = panel.table_name.clone() {
      remember_open_table(&panel.payload, &table, cx.weak_entity(), window, cx);
    }
    panel
  }

  pub(in crate::workspace) fn new_sql(
    sql: String,
    payload: DialectPayload,
    schema: Option<String>,
    page_size: usize,
    runtime: Runtime,
    history_run_id: Option<String>,
    window: &mut Window,
    cx: &mut Context<Self>,
  ) -> Self {
    let beautify = workspace_snapshot_for_window(window, cx)
      .map(|snapshot| snapshot.settings.default_beautify)
      .unwrap_or(true);
    let data = GridData::with_defaults(page_size, sql.clone(), beautify);
    let table_state = cx.new(|cx| {
      TableState::new(GridDelegate::new(data.clone(), payload.dialect.clone()), window, cx)
        .cell_selectable(true)
        .row_header(false)
        .col_movable(false)
        .col_resizable(true)
    });
    let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(rust_i18n::t!("app.filter")));
    let where_input = cx.new(|cx| InputState::new(window, cx).placeholder("id > 1"));
    let order_input = cx.new(|cx| InputState::new(window, cx).placeholder("id DESC"));
    let mut panel = Self {
      focus: cx.focus_handle().tab_stop(true),
      title: sql_preview(&sql, 32).into(),
      table_name: None,
      row_count: None,
      payload,
      schema,
      runtime,
      data,
      state: LoadState::Idle,
      table: table_state,
      filter_input,
      where_input,
      order_input,
      sync_order_input: false,
      requests: crate::query_request::QueryRequestTracker::default(),
      register_retries: 0,
      history_run_id,
      task: None,
      export_request_id: None,
      window_id: window.window_handle().window_id(),
      _subscriptions: Vec::new(),
    };
    panel.bind_table_menu(cx);
    panel.reload(cx);
    panel
  }

  pub(in crate::workspace) fn set_history_run_id(&mut self, id: Option<String>) {
    self.history_run_id = id;
  }

  pub(in crate::workspace) fn rerun(&mut self, sql: String, schema: Option<String>, cx: &mut Context<Self>) {
    self.title = sql_preview(&sql, 32).into();
    self.data.sql = sql.clone();
    self.data.source_sql = sql;
    self.schema = schema;
    self.data.page = 0;
    self.reload(cx);
  }

  fn finish_history_run(&mut self, ok: bool, elapsed_ms: Option<u128>, cx: &mut Context<Self>) {
    let Some(id) = self.history_run_id.take() else {
      return;
    };
    defer_workspace(self.window_id, cx, move |ws, cx| {
      if crate::persist::complete_query_run(&mut ws.workspace.runs, &id, ok, elapsed_ms) {
        ws.persist_all_and_sync(cx);
        ws.rebuild_explorer(cx);
        cx.notify();
      }
    });
  }

  fn query_schema(&self) -> Option<String> {
    crate::editor_session::query_schema_for_dialect(&self.payload.dialect, self.schema.as_deref())
  }

  fn csv_params(&self, cx: &App) -> crate::file_read::CsvReadParams {
    read_workspace_snapshot(self.window_id, cx)
      .map(|snapshot| snapshot.settings.csv.clone())
      .unwrap_or_default()
  }

  fn browse_table_name(&self, cx: &App) -> Option<String> {
    self.table_name.as_ref().map(|table| {
      crate::file_read::rewrite_table_expr(table, &self.payload.dialect, &self.csv_params(cx))
    })
  }

  fn can_export(&self) -> bool {
    crate::capabilities::can_export(&self.payload.dialect)
  }

  fn pull_grid_layout(&mut self, cx: &App) {
    let data = &self.table.read(cx).delegate().data;
    self.data.column_widths = data.column_widths.clone();
    self.data.pinned_left = data.pinned_left.clone();
    self.data.pinned_right = data.pinned_right.clone();
    self.data.transposed = data.transposed;
    self.data.beautify = data.beautify;
  }

  fn publish_selection_stats(&self, cx: &mut Context<Self>) {
    let stats = self.table.read(cx).delegate().current_selection_stats();
    let label = format_selection_stats(&stats);
    defer_workspace(self.window_id, cx, move |ws, cx| {
      if ws.selection_stats.as_ref() != label {
        ws.selection_stats = label.into();
        cx.notify();
      }
    });
  }

  fn bind_table_menu(&mut self, cx: &mut Context<Self>) {
    self._subscriptions.push(cx.subscribe(&self.table, |this, table, event: &TableEvent, cx| {
      if let TableEvent::RightClickedCell(row, _) = event {
        let row = *row;
        let table = table.clone();
        cx.defer(move |cx| {
          table.update(cx, |table, cx| table.set_right_clicked_row(Some(row), cx));
        });
      }
      if let TableEvent::ColumnWidthsChanged(widths) = event {
        let precision = read_workspace_snapshot(this.window_id, cx)
          .map(|snapshot| crate::grid_layout::clamp_precision(snapshot.settings.precision))
          .unwrap_or(crate::grid_layout::DEFAULT_PRECISION);
        table.update(cx, |table, _| {
          table.delegate_mut().apply_widths(widths, precision);
        });
        this.pull_grid_layout(cx);
      }
    }));
    self._subscriptions.push(cx.observe(&self.table, |this, table, cx| {
      let order_by = table.read(cx).delegate().data.order_by.clone();
      if order_by != this.data.order_by && matches!(this.state, LoadState::Loaded) {
        this.pull_grid_layout(cx);
        this.data.order_by = order_by;
        this.sync_order_input = this.table_name.is_some();
        this.data.page = 0;
        this.reload(cx);
        return;
      }
      this.publish_selection_stats(cx);
    }));
  }

  fn bind_clause_inputs(&mut self, cx: &mut Context<Self>) {
    if self.table_name.is_none() {
      return;
    }
    self._subscriptions.push(cx.subscribe(&self.where_input, |this, _, event, cx| {
      if matches!(event, InputEvent::PressEnter { .. }) {
        this.apply_table_clauses(cx);
      }
    }));
    self._subscriptions.push(cx.subscribe(&self.order_input, |this, _, event, cx| {
      if matches!(event, InputEvent::PressEnter { .. }) {
        this.apply_table_clauses(cx);
      }
    }));
  }

  fn set_page_size(&mut self, size: usize, cx: &mut Context<Self>) {
    let size = size.max(1);
    if self.data.page_size == size {
      return;
    }
    self.data.page_size = size;
    self.data.page = 0;
    defer_workspace(self.window_id, cx, move |ws, cx| {
      ws.settings.page_size = size;
      ws.persist_all_and_sync(cx);
      cx.notify();
    });
    self.reload(cx);
  }

  fn right_clicked_clause(&self, cx: &App) -> Option<String> {
    let table = self.table.read(cx);
    let (row, col) = table
      .delegate()
      .menu_target_cell()
      .or_else(|| table.right_clicked_cell())
      .or_else(|| table.selected_cell())?;
    let (name, value) = table.delegate().cell_value(row, col)?;
    Some(crate::copy::filter_clause_value(
      &name,
      &value,
      &self.payload.dialect,
    ))
  }

  fn copy_cell_where(&mut self, cx: &mut Context<Self>) {
    if let Some(clause) = self.right_clicked_clause(cx) {
      cx.write_to_clipboard(ClipboardItem::new_string(clause));
    }
  }

  fn filter_by_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let Some(clause) = self.right_clicked_clause(cx) else {
      return;
    };
    let merged = crate::copy::merge_where(self.data.where_sql.as_deref(), &clause);
    if self.table_name.is_some() {
      self.where_input.update(cx, |state, cx| {
        state.set_value(merged.clone(), window, cx);
      });
      self.apply_table_clauses(cx);
    } else {
      self.data.where_sql = Some(merged);
      self.data.page = 0;
      self.reload(cx);
    }
  }

  fn apply_table_clauses(&mut self, cx: &mut Context<Self>) {
    if self.table_name.is_none() {
      return;
    }
    let where_sql = self.where_input.read(cx).value().trim().to_string();
    let order_by = self.order_input.read(cx).value().trim().to_string();
    self.data.where_sql = if where_sql.is_empty() { None } else { Some(where_sql.clone()) };
    self.data.order_by = if order_by.is_empty() { None } else { Some(order_by.clone()) };
    self.table.update(cx, |table, _| {
      table.delegate_mut().data.order_by = self.data.order_by.clone();
      table.delegate_mut().invalidate_display();
    });
    if !where_sql.is_empty() || !order_by.is_empty() {
      defer_workspace(self.window_id, cx, move |ws, cx| {
        if !where_sql.is_empty() {
          crate::persist::push_clause_term(&mut ws.workspace.where_history, &where_sql);
        }
        if !order_by.is_empty() {
          crate::persist::push_clause_term(&mut ws.workspace.order_by_history, &order_by);
        }
        ws.persist_all_and_sync(cx);
      });
    }
    self.data.page = 0;
    self.reload(cx);
  }

  fn apply_history_term(&mut self, term: String, where_clause: bool, window: &mut Window, cx: &mut Context<Self>) {
    if where_clause {
      self.where_input.update(cx, |state, cx| state.set_value(term, window, cx));
    } else {
      self.order_input.update(cx, |state, cx| state.set_value(term, window, cx));
    }
    self.apply_table_clauses(cx);
  }

  pub(in crate::workspace) fn cancel_query(&mut self, cx: &mut Context<Self>) {
    if let Some(rid) = self.requests.cancel() {
      unregister_window_request_id(self.window_id, &rid, cx);
      let _ = self.runtime.engine.cancel(rid);
    }
    self.task = None;
    if let Some(export_id) = self.export_request_id.take() {
      let _ = self.runtime.engine.cancel(export_id);
    }
    self.finish_history_run(false, None, cx);
    cx.notify();
  }

  fn refresh_row_count(&mut self, cx: &mut Context<Self>) {
    let Some(table) = self.browse_table_name(cx) else {
      self.row_count = None;
      return;
    };
    let runtime = self.runtime.clone();
    let payload = self.payload.clone();
    let condition = self.data.where_sql.clone().unwrap_or_default();
    cx.spawn(async move |this, cx| {
      let result = cx
        .background_spawn(async move { runtime.block_on(runtime.engine.table_row_count(&table, &condition, payload)) })
        .await;
      _ = this.update(cx, |this, cx| {
        this.row_count = result.ok();
        cx.notify();
      });
    })
    .detach();
  }

  fn reload(&mut self, cx: &mut Context<Self>) {
    self.pull_grid_layout(cx);
    if let Some(prev) = self.requests.active_id().map(|id| id.to_string()) {
      unregister_window_request_id(self.window_id, &prev, cx);
      let _ = self.runtime.engine.cancel(prev);
    }
    let (request_id, rid, _) = self.requests.begin();
    self.state = LoadState::Loading;
    self.task = None;
    cx.notify();
    let runtime = self.runtime.clone();
    let payload = self.payload.clone();
    let schema = self.query_schema();
    let table_name = self.browse_table_name(cx);
    self.data.order_by = self.table.read(cx).delegate().data.order_by.clone();
    let source_sql = if self.data.source_sql.trim().is_empty() {
      self.data.sql.clone()
    } else {
      self.data.source_sql.clone()
    };
    let page = self.data.page;
    let page_size = self.data.page_size.max(1);
    let where_sql = self.data.where_sql.clone();
    let order_by = self.data.order_by.clone();
    let select_extras = crate::sql::normalize_select_extras(self.data.select_extras.as_deref());
    register_window_request_id(self.window_id, rid.clone(), cx);
    let rid_for_workspace = rid.clone();
    defer_workspace(self.window_id, cx, move |this, _| {
      this.last_request_id = Some(rid_for_workspace);
    });
    self.task = Some(cx.spawn(async move |this, cx| {
      let result = cx
        .background_spawn({
          let rid = rid.clone();
          async move {
          if let Some(table) = table_name {
            runtime.block_on(runtime.engine.query_table(
              &table,
              page_size,
              page * page_size,
              order_by,
              where_sql,
              select_extras,
              payload,
              Some(rid),
            ))
          } else {
            let sql = crate::sql::wrap_sql_result(
              &source_sql,
              select_extras.as_deref(),
              where_sql.as_deref(),
              order_by.as_deref(),
            );
            runtime.block_on(runtime.engine.paging_query(
              sql,
              page_size,
              page * page_size,
              payload,
              schema,
              Some(rid),
            ))
          }
        }
        })
        .await;
      _ = this.update(cx, |this, cx| {
        unregister_window_request_id(this.window_id, &rid, cx);
        this.requests.finish(&rid);
        if !this.requests.is_current(request_id) {
          return;
        }
        match result.and_then(|resp| {
          if resp.code != 0 {
            Err(resp.message)
          } else {
            resp.to_preview_rows().map(|(cols, rows)| (resp.total, resp.elapsed, resp.sql, cols, rows))
          }
        }) {
          Ok((total, elapsed, sql, cols, rows)) => {
            this.data.columns = cols;
            this.data.rows = rows;
            this.data.total = total;
            this.data.elapsed_ms = elapsed;
            if let Some(sql) = sql {
              this.data.sql = sql;
            }
            this.state = LoadState::Loaded;
            this.register_retries = 0;
            this.sync_table(cx);
            this.refresh_row_count(cx);
            let rows = this.data.total.max(this.data.rows.len());
            let elapsed = this.data.elapsed_ms;
            this.finish_history_run(true, elapsed, cx);
            let sql: SharedString = this.data.sql.clone().into();
            defer_workspace(this.window_id, cx, move |ws, cx| {
              ws.last_rows = rows;
              ws.last_elapsed = elapsed;
              ws.last_sql = sql;
              cx.notify();
            });
          }
          Err(err) => {
            if crate::query_request::should_retry_unregistered(
              &err,
              this.register_retries,
              20,
              this.requests.is_current(request_id),
            ) {
              this.register_retries += 1;
              this.state = LoadState::Loading;
              cx.spawn(async move |this, cx| {
                cx.background_executor()
                  .timer(Duration::from_millis(150))
                  .await;
                _ = this.update(cx, |this, cx| {
                  if !this.requests.is_current(request_id) {
                    return;
                  }
                  this.reload(cx);
                });
              })
              .detach();
            } else {
              this.state = LoadState::Failed(err);
              this.finish_history_run(false, None, cx);
            }
          }
        }
        cx.notify();
      });
    }));
  }

  fn sync_table(&mut self, cx: &mut Context<Self>) {
    self.pull_grid_layout(cx);
    self.table.update(cx, |table, cx| {
      table.delegate_mut().replace_data(self.data.clone());
      table.delegate_mut().clear_selection();
      table.refresh(cx);
      cx.notify();
    });
    self.publish_selection_stats(cx);
  }

  fn refresh_table_layout(&mut self, cx: &mut Context<Self>) {
    self.pull_grid_layout(cx);
    self.table.update(cx, |table, cx| {
      table.delegate_mut().data.pinned_left = self.data.pinned_left.clone();
      table.delegate_mut().data.pinned_right = self.data.pinned_right.clone();
      table.delegate_mut().data.column_widths = self.data.column_widths.clone();
      table.delegate_mut().data.transposed = self.data.transposed;
      table.delegate_mut().data.beautify = self.data.beautify;
      table.delegate_mut().invalidate_display();
      table.refresh(cx);
      cx.notify();
    });
  }

  fn pin_menu_column(&mut self, side: Option<PinSide>, cx: &mut Context<Self>) {
    let Some(name) = menu_column_name(self.table.read(cx).delegate()) else {
      return;
    };
    self.table.update(cx, |table, _| match side {
      Some(side) => table.delegate_mut().pin_named(&name, side),
      None => table.delegate_mut().unpin_named(&name),
    });
    self.refresh_table_layout(cx);
    cx.notify();
  }

  fn clear_pinned_columns(&mut self, cx: &mut Context<Self>) {
    self.table.update(cx, |table, _| table.delegate_mut().clear_pins());
    self.refresh_table_layout(cx);
    cx.notify();
  }

  fn copy(&self, format: CopyFormat, cx: &App) {
    let cols: Vec<String> = self.data.visible_columns().into_iter().map(|c| c.name).collect();
    let table = self.table.read(cx);
    if let Some((copy_cols, matrix)) = table.delegate().selected_copy() {
      let text = format_rows(&copy_cols, &matrix, format, true);
      cx.write_to_clipboard(ClipboardItem::new_string(text));
      return;
    }
    let rows_owned: Vec<Map<String, Value>> = if let Some((row_ix, col_ix)) = table.right_clicked_cell() {
      if let Some((name, value)) = table.delegate().cell_value(row_ix, col_ix) {
        let mut row = Map::new();
        row.insert(name, value);
        vec![row]
      } else {
        self.data.filtered_rows().into_iter().cloned().collect()
      }
    } else if let Some(row_ix) = table.right_clicked_row().or(table.selected_row()) {
      self
        .data
        .filtered_rows()
        .get(row_ix)
        .map(|row| vec![(*row).clone()])
        .unwrap_or_default()
    } else if let Some((row_ix, col_ix)) = table.selected_cell() {
      if let Some((name, value)) = table.delegate().cell_value(row_ix, col_ix) {
        let mut row = Map::new();
        row.insert(name, value);
        vec![row]
      } else {
        self.data.filtered_rows().into_iter().cloned().collect()
      }
    } else {
      self.data.filtered_rows().into_iter().cloned().collect()
    };
    let copy_cols = if rows_owned.len() == 1
      && rows_owned[0].len() == 1
      && table.right_clicked_cell().or(table.selected_cell()).is_some()
      && table.selected_row().is_none()
    {
      rows_owned[0].keys().cloned().collect()
    } else {
      cols
    };
    let matrix = maps_to_matrix(&copy_cols, &rows_owned);
    let text = format_rows(&copy_cols, &matrix, format, true);
    cx.write_to_clipboard(ClipboardItem::new_string(text));
  }

  fn apply_filter_where(&mut self, cx: &mut Context<Self>) {
    let filter = self.filter_input.read(cx).value().trim().to_string();
    if filter.is_empty() {
      self.data.where_sql = None;
    } else {
      let escaped = filter.replace('\'', "''");
      let clauses: Vec<String> = self
        .data
        .visible_columns()
        .into_iter()
        .map(|col| {
          format!(
            "CAST({} AS VARCHAR) LIKE '%{escaped}%'",
            crate::sql::quote_ident_for(&col.name, &self.payload.dialect)
          )
        })
        .collect();
      if !clauses.is_empty() {
        self.data.where_sql = Some(clauses.join(" OR "));
      }
    }
    self.data.page = 0;
    self.reload(cx);
  }

  fn show_sql_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let sql = self.data.sql.clone();
    window.open_dialog(cx, move |dialog, _, _| {
      let sql = sql.clone();
      dialog
        .title(rust_i18n::t!("app.show_sql").to_string())
        .w(px(560.))
        .child(div().text_sm().child(sql.clone()))
        .footer(
          DialogFooter::new().child(
            Button::new("copy-sql")
              .outline()
              .label(rust_i18n::t!("app.copy_sql").to_string())
              .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(sql.clone()));
              }),
          ),
        )
    });
  }

  fn open_hidden_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let columns: Vec<String> = self.data.columns.iter().map(|c| c.name.clone()).collect();
    let hidden = self.data.hidden.clone();
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, _| {
      let view = view.clone();
      dialog
        .title(rust_i18n::t!("app.data_columns").to_string())
        .w(px(360.))
        .child(
          v_flex().gap_2().children(columns.iter().enumerate().map(|(ix, name)| {
            let checked = !hidden.iter().any(|h| h == name);
            let name = name.clone();
            let view = view.clone();
            Checkbox::new(("col-vis", ix))
              .label(name.clone())
              .checked(checked)
              .on_change(move |visible, _, cx| {
                if let Some(panel) = view.upgrade() {
                  panel.update(cx, |this, cx| {
                    if *visible {
                      this.data.hidden.retain(|h| h != &name);
                    } else if !this.data.hidden.iter().any(|h| h == &name) {
                      this.data.hidden.push(name.clone());
                    }
                    this.sync_table(cx);
                    cx.notify();
                  });
                }
              })
          })),
        )
    });
  }

  fn open_computed_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let name = cx.new(|cx| InputState::new(window, cx));
    let expr = cx.new(|cx| InputState::new(window, cx));
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, _| {
      let name = name.clone();
      let expr = expr.clone();
      let view = view.clone();
      dialog
        .title(rust_i18n::t!("app.computed_columns").to_string())
        .w(px(440.))
        .child(
          Form::vertical()
            .child(
              field()
                .label(rust_i18n::t!("app.computed_name").to_string())
                .child(Input::new(&name)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.computed_sql").to_string())
                .description(rust_i18n::t!("app.computed_hint").to_string())
                .child(Input::new(&expr)),
            ),
        )
        .footer(
          DialogFooter::new()
            .child(
              Button::new("computed-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("computed-apply")
                .primary()
                .label(rust_i18n::t!("app.apply").to_string())
                .on_click({
                  let name = name.clone();
                  let expr = expr.clone();
                  let view = view.clone();
                  move |_, window, cx| {
                    let alias = name.read(cx).value().trim().to_string();
                    let sql = expr.read(cx).value().trim().to_string();
                    if alias.is_empty() || sql.is_empty() {
                      return;
                    }
                    if let Some(panel) = view.upgrade() {
                      panel.update(cx, |this, cx| {
                        let extra = format!("{sql} AS {}", crate::sql::quote_ident_for(&alias, &this.payload.dialect));
                        this.data.select_extras = Some(match &this.data.select_extras {
                          Some(existing) if !existing.is_empty() => format!("{existing}, {extra}"),
                          _ => extra,
                        });
                        this.reload(cx);
                      });
                    }
                    window.close_dialog(cx);
                  }
                }),
            ),
        )
    });
  }

  fn export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if !self.can_export() {
      window.push_notification(
        (
          gpui_kit::component::notification::NotificationType::Warning,
          rust_i18n::t!("app.export_unsupported").to_string(),
        ),
        cx,
      );
      return;
    }
    let format = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(vec!["csv", "tsv", "json", "parquet", "xlsx"]),
        Some(IndexPath::new(0)),
        window,
        cx,
      )
    });
    let header = cx.new(|_| true);
    let json_array = cx.new(|_| true);
    let delimiter = cx.new(|cx| InputState::new(window, cx).default_value(","));
    let quote = cx.new(|cx| InputState::new(window, cx).default_value("\""));
    let compression = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(vec!["zstd", "snappy", "gzip", "brotli", "lz4", "uncompressed"]),
        Some(IndexPath::new(0)),
        window,
        cx,
      )
    });
    let compression_level = cx.new(|cx| InputState::new(window, cx).default_value("3"));
    let sql = self.data.sql.clone();
    let payload = self.payload.clone();
    let schema = self.query_schema();
    let runtime = self.runtime.clone();
    let default_name = format!("{}.csv", self.title);
    let view = cx.entity().downgrade();
    window.open_dialog(cx, move |dialog, _, cx| {
      let format = format.clone();
      let header = header.clone();
      let json_array = json_array.clone();
      let delimiter = delimiter.clone();
      let quote = quote.clone();
      let compression = compression.clone();
      let compression_level = compression_level.clone();
      let sql = sql.clone();
      let payload = payload.clone();
      let schema = schema.clone();
      let runtime = runtime.clone();
      let default_name = default_name.clone();
      let view = view.clone();
      let header_on = *header.read(cx);
      let json_array_on = *json_array.read(cx);
      dialog
        .title(rust_i18n::t!("app.export").to_string())
        .w(px(440.))
        .child(
          Form::vertical()
            .child(
              field()
                .label(rust_i18n::t!("app.export_format").to_string())
                .child(Select::new(&format)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.include_header").to_string())
                .child(
                  Checkbox::new("export-header")
                    .checked(header_on)
                    .on_change({
                      let header = header.clone();
                      move |checked, _, cx| {
                        header.update(cx, |value, _| *value = *checked);
                      }
                    }),
                ),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.delimiter").to_string())
                .child(Input::new(&delimiter)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.quote").to_string())
                .child(Input::new(&quote)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.json_array").to_string())
                .child(
                  Checkbox::new("export-json-array")
                    .checked(json_array_on)
                    .on_change({
                      let json_array = json_array.clone();
                      move |checked, _, cx| {
                        json_array.update(cx, |value, _| *value = *checked);
                      }
                    }),
                ),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.compression").to_string())
                .child(Select::new(&compression)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.compression_level").to_string())
                .child(Input::new(&compression_level)),
            ),
        )
        .footer(
          DialogFooter::new()
            .child(
              Button::new("export-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("export-save")
                .primary()
                .label(rust_i18n::t!("app.export").to_string())
                .on_click({
                  let format = format.clone();
                  let header = header.clone();
                  let json_array = json_array.clone();
                  let delimiter = delimiter.clone();
                  let quote = quote.clone();
                  let compression = compression.clone();
                  let compression_level = compression_level.clone();
                  let view = view.clone();
                  move |_, window, cx| {
                    let fmt = format
                      .read(cx)
                      .selected_value()
                      .copied()
                      .unwrap_or("csv")
                      .to_string();
                    let include_header = *header.read(cx);
                    let json_array_on = *json_array.read(cx);
                    let delimiter_value = delimiter.read(cx).value().to_string();
                    let quote_value = quote.read(cx).value().to_string();
                    let compression_value = compression
                      .read(cx)
                      .selected_value()
                      .copied()
                      .unwrap_or("zstd")
                      .to_string();
                    let compression_level_value = compression_level
                      .read(cx)
                      .value()
                      .trim()
                      .parse::<i32>()
                      .ok();
                    let file_name = default_name.replace(".csv", &format!(".{fmt}"));
                    let forced_path = std::env::var("GPUI_EXPORT_PATH").ok().filter(|s| !s.is_empty());
                    let rx = if forced_path.is_none() {
                      Some(cx.prompt_for_new_path(
                        &std::env::current_dir().unwrap_or_default(),
                        Some(&file_name),
                      ))
                    } else {
                      None
                    };
                    let sql = sql.clone();
                    let payload = payload.clone();
                    let schema = schema.clone();
                    let runtime = runtime.clone();
                    let view = view.clone();
                    let handle = window.window_handle();
                    window.close_dialog(cx);
                    cx.spawn(async move |cx| {
                      let path = if let Some(path) = forced_path {
                        Some(std::path::PathBuf::from(path))
                      } else if let Some(rx) = rx {
                        rx.await.ok().and_then(|result| result.ok()).flatten()
                      } else {
                        None
                      };
                      if let Some(path) = path {
                        let file = path.to_string_lossy().to_string();
                        let request_id = crate::persist::new_id();
                        let options = connector::utils::ExportOptions {
                          header: Some(include_header),
                          delimiter: Some(if fmt == "tsv" {
                            "\t".into()
                          } else if delimiter_value.is_empty() {
                            ",".into()
                          } else {
                            delimiter_value
                          }),
                          quote: Some(if quote_value.is_empty() { "\"".into() } else { quote_value }),
                          compression: Some(compression_value.clone()),
                          compression_level: parquet_compression_level(&fmt, &compression_value, compression_level_value),
                          json_array: Some(json_array_on),
                        };
                        let _ = cx.update(|cx| {
                          if let Some(panel) = view.upgrade() {
                            panel.update(cx, |this, _| this.export_request_id = Some(request_id.clone()));
                          }
                          let _ = handle.update(cx, |_, window, cx| {
                            let runtime = runtime.clone();
                            let request_id = request_id.clone();
                            let view = view.clone();
                            window.open_dialog(cx, move |dialog, _, _| {
                              let runtime = runtime.clone();
                              let request_id = request_id.clone();
                              let view = view.clone();
                              dialog
                                .title(rust_i18n::t!("app.export_running").to_string())
                                .child(rust_i18n::t!("app.export_running_hint").to_string())
                                .footer(
                                  DialogFooter::new().child(
                                    Button::new("export-cancel-running")
                                      .label(rust_i18n::t!("app.cancel").to_string())
                                      .on_click(move |_, window, cx| {
                                        let _ = runtime.engine.cancel(request_id.clone());
                                        if let Some(panel) = view.upgrade() {
                                          panel.update(cx, |this, _| this.export_request_id = None);
                                        }
                                        window.close_dialog(cx);
                                      }),
                                  ),
                                )
                            });
                          });
                        });
                        let result = cx
                          .background_spawn({
                            let request_id = request_id.clone();
                            async move {
                              runtime.block_on(runtime.engine.export(
                                sql,
                                file,
                                Some(fmt),
                                Some(options),
                                payload,
                                schema,
                                Some(request_id),
                              ))
                            }
                          })
                          .await;
                        let _ = cx.update(|cx| {
                          let cancelled = view
                            .upgrade()
                            .map(|panel| panel.read(cx).export_request_id.is_none())
                            .unwrap_or(false);
                          if let Some(panel) = view.upgrade() {
                            panel.update(cx, |this, _| this.export_request_id = None);
                          }
                          let _ = handle.update(cx, |_, window, cx| {
                            window.close_dialog(cx);
                            let (kind, message) = if cancelled {
                              (
                                gpui_kit::component::notification::NotificationType::Warning,
                                rust_i18n::t!("app.export_cancelled").to_string(),
                              )
                            } else {
                              match result {
                                Ok(()) => (
                                  gpui_kit::component::notification::NotificationType::Info,
                                  rust_i18n::t!("app.export_ok").to_string(),
                                ),
                                Err(err) => (
                                  gpui_kit::component::notification::NotificationType::Error,
                                  format!("{}: {err}", rust_i18n::t!("app.export_failed")),
                                ),
                              }
                            };
                            window.push_notification((kind, message), cx);
                          });
                        });
                      }
                    })
                    .detach();
                  }
                }),
            ),
        )
    });
  }

  fn selected_cell(&self, cx: &App) -> Option<(String, Value)> {
    let table = self.table.read(cx);
    if let Some((row, col)) = table
      .delegate()
      .menu_target_cell()
      .or_else(|| table.right_clicked_cell())
      .or_else(|| table.selected_cell())
    {
      return table.delegate().cell_value(row, col);
    }
    if let Some(row) = table.right_clicked_row().or(table.selected_row()) {
      return table.delegate().cell_value(row, 0);
    }
    table.delegate().cell_value(0, 0)
  }

  fn open_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let col_name = self
      .selected_cell(cx)
      .map(|(name, _)| name)
      .or_else(|| self.data.columns.first().map(|c| c.name.clone()));
    let Some(col_name) = col_name else {
      return;
    };
    if !self.data.columns.iter().any(|c| c.name == col_name) {
      return;
    }
    let dialect = self.payload.dialect.clone();
    let extras = crate::sql::normalize_select_extras(self.data.select_extras.as_deref());
    let (stats_sql, dist_sql) = if let Some(table) = self.browse_table_name(cx) {
      profile_from_table(
        &table,
        &col_name,
        &dialect,
        self.data.where_sql.as_deref(),
        extras.as_deref(),
      )
    } else {
      let source_sql = if self.data.source_sql.trim().is_empty() {
        self.data.sql.clone()
      } else {
        self.data.source_sql.clone()
      };
      let wrapped = crate::sql::wrap_sql_result(
        &source_sql,
        extras.as_deref(),
        self.data.where_sql.as_deref(),
        None,
      );
      profile_from_sql(&wrapped, &col_name, &dialect)
    };
    let runtime = self.runtime.clone();
    let payload = self.payload.clone();
    let schema = self.query_schema();
    cx.spawn_in(window, async move |this, cx| {
      let result = cx
        .background_spawn({
          let runtime = runtime.clone();
          let payload = payload.clone();
          let schema = schema.clone();
          async move {
            let stats = runtime.block_on(runtime.engine.query(
              stats_sql,
              0,
              0,
              payload.clone(),
              schema.clone(),
              None,
            ))?;
            let dist = runtime.block_on(runtime.engine.query(dist_sql, 0, 0, payload, schema, None))?;
            if stats.code != 0 {
              return Err(stats.message);
            }
            if dist.code != 0 {
              return Err(dist.message);
            }
            let (_, stats_rows) = stats.to_preview_rows()?;
            let (_, dist_rows) = dist.to_preview_rows()?;
            let stats_row = stats_rows.into_iter().next().unwrap_or_default();
            Ok(profile_from_query_rows(&col_name, &stats_row, &dist_rows))
          }
        })
        .await;
      let _ = this.update_in(cx, |_, window, cx| match result {
        Ok(profile) => show_profile_sheet(profile, window, cx),
        Err(err) => {
          window.push_notification(
            (
              gpui_kit::component::notification::NotificationType::Error,
              err,
            ),
            cx,
          );
        }
      });
    })
    .detach();
  }

  fn analysis_source_sql(&self, csv: &crate::file_read::CsvReadParams) -> String {
    let extras = crate::sql::normalize_select_extras(self.data.select_extras.as_deref());
    if let Some(table) = &self.table_name {
      let table_expr = crate::file_read::rewrite_table_expr(table, &self.payload.dialect, csv);
      let table_sql = if let Some(extras) = extras.as_deref() {
        format!(
          "SELECT *{extras} FROM {}",
          crate::sql::quote_table_expr(&table_expr, &self.payload.dialect)
        )
      } else {
        format!(
          "SELECT * FROM {}",
          crate::sql::quote_table_expr(&table_expr, &self.payload.dialect)
        )
      };
      if let Some(where_sql) = self.data.where_sql.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        format!("SELECT * FROM (\n{table_sql}\n) AS __duckling_src WHERE {where_sql}")
      } else {
        table_sql
      }
    } else {
      let source_sql = if self.data.source_sql.trim().is_empty() {
        self.data.sql.clone()
      } else {
        self.data.source_sql.clone()
      };
      crate::sql::wrap_sql_result(
        &source_sql,
        extras.as_deref(),
        self.data.where_sql.as_deref(),
        None,
      )
    }
  }

  fn open_pivot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let cols: Vec<String> = self.data.columns.iter().map(|c| c.name.clone()).collect();
    if cols.is_empty() {
      return;
    }
    let none = rust_i18n::t!("app.none").to_string();
    let mut col_choices = vec![none.clone()];
    col_choices.extend(cols.clone());
    let dim = cx.new(|cx| {
      SelectState::new(SearchableVec::new(cols.clone()), Some(IndexPath::new(0)), window, cx)
    });
    let col_dim = cx.new(|cx| {
      SelectState::new(SearchableVec::new(col_choices), Some(IndexPath::new(0)), window, cx)
    });
    let measure = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(cols.clone()),
        Some(IndexPath::new(cols.len().saturating_sub(1))),
        window,
        cx,
      )
    });
    let agg = cx.new(|cx| {
      SelectState::new(
        SearchableVec::new(vec!["count", "sum", "avg", "min", "max"]),
        Some(IndexPath::new(1)),
        window,
        cx,
      )
    });
    let source_sql = self.analysis_source_sql(&self.csv_params(cx));
    let dialect = self.payload.dialect.clone();
    let payload = self.payload.clone();
    let schema = self.query_schema();
    let runtime = self.runtime.clone();
    let page_size = self.data.page_size;
    window.open_dialog(cx, move |dialog, _, _| {
      let dim = dim.clone();
      let col_dim = col_dim.clone();
      let measure = measure.clone();
      let agg = agg.clone();
      let source_sql = source_sql.clone();
      let dialect = dialect.clone();
      let payload = payload.clone();
      let schema = schema.clone();
      let runtime = runtime.clone();
      let none = none.clone();
      dialog
        .title(rust_i18n::t!("app.pivot").to_string())
        .w(px(440.))
        .child(
          Form::vertical()
            .child(
              field()
                .label(rust_i18n::t!("app.row_dimension").to_string())
                .child(Select::new(&dim)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.column_dimension").to_string())
                .child(Select::new(&col_dim)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.measure").to_string())
                .child(Select::new(&measure)),
            )
            .child(
              field()
                .label(rust_i18n::t!("app.aggregation").to_string())
                .child(Select::new(&agg)),
            ),
        )
        .footer(
          DialogFooter::new()
            .child(
              Button::new("pivot-cancel")
                .label(rust_i18n::t!("app.cancel").to_string())
                .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
              Button::new("pivot-run")
                .primary()
                .label(rust_i18n::t!("app.apply").to_string())
                .on_click({
                  let dim = dim.clone();
                  let col_dim = col_dim.clone();
                  let measure = measure.clone();
                  let agg = agg.clone();
                  move |_, window, cx| {
                    let row = dim.read(cx).selected_value().cloned().unwrap_or_default();
                    let column = col_dim.read(cx).selected_value().cloned().unwrap_or_default();
                    let measure_name = measure.read(cx).selected_value().cloned().unwrap_or_default();
                    let agg_name = agg.read(cx).selected_value().copied().unwrap_or("sum");
                    let agg = match agg_name {
                      "count" => Agg::Count,
                      "avg" => Agg::Avg,
                      "min" => Agg::Min,
                      "max" => Agg::Max,
                      _ => Agg::Sum,
                    };
                    let source_sql = source_sql.clone();
                    let dialect = dialect.clone();
                    let payload = payload.clone();
                    let schema = schema.clone();
                    let runtime = runtime.clone();
                    let none = none.clone();
                    let handle = window.window_handle();
                    window.close_dialog(cx);
                    cx.spawn(async move |cx| {
                      let sql = if column.is_empty() || column == none {
                        pivot_sql(&source_sql, &[row], &[], &measure_name, agg, &dialect)
                      } else {
                        let distinct_sql = distinct_values_sql(
                          &source_sql,
                          &column,
                          &dialect,
                          COLUMN_CARDINALITY_WARN + 1,
                        );
                        let query = cx
                          .background_spawn({
                            let runtime = runtime.clone();
                            let payload = payload.clone();
                            let schema = schema.clone();
                            async move {
                              runtime.block_on(runtime.engine.query(distinct_sql, 0, 0, payload, schema, None))
                            }
                          })
                          .await;
                        let resp = match query {
                          Ok(resp) if resp.code == 0 => resp,
                          Ok(resp) => {
                            let _ = cx.update(|cx| {
                              let _ = handle.update(cx, |_, window, cx| {
                                window.push_notification(
                                  (
                                    gpui_kit::component::notification::NotificationType::Error,
                                    resp.message,
                                  ),
                                  cx,
                                );
                              });
                            });
                            return;
                          }
                          Err(err) => {
                            let _ = cx.update(|cx| {
                              let _ = handle.update(cx, |_, window, cx| {
                                window.push_notification(
                                  (
                                    gpui_kit::component::notification::NotificationType::Error,
                                    err,
                                  ),
                                  cx,
                                );
                              });
                            });
                            return;
                          }
                        };
                        let values = resp
                          .to_preview_rows()
                          .ok()
                          .map(|(_, rows)| {
                            rows
                              .into_iter()
                              .filter_map(|row| {
                                row
                                  .get("value")
                                  .or_else(|| row.values().next())
                                  .map(|v| crate::copy::cell_text(Some(v)))
                              })
                              .filter(|v| !v.is_empty())
                              .collect::<Vec<_>>()
                          })
                          .unwrap_or_default();
                        if values.len() > COLUMN_CARDINALITY_WARN {
                          let _ = cx.update(|cx| {
                            let _ = handle.update(cx, |_, window, cx| {
                              window.push_notification(
                                (
                                  gpui_kit::component::notification::NotificationType::Warning,
                                  rust_i18n::t!("app.high_cardinality").to_string(),
                                ),
                                cx,
                              );
                            });
                          });
                        }
                        let capped: Vec<String> = values.into_iter().take(COLUMN_CARDINALITY_WARN).collect();
                        crosstab_sql(&source_sql, &row, &column, &capped, &measure_name, agg, &dialect)
                      };
                      let _ = cx.update(|cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                          if let Some(ws) = workspace_for_id(window.window_handle().window_id(), cx).or_else(|| current_workspace(cx)) {
                            let panel = cx.new(|cx| {
                              ResultPanel::new_sql(sql, payload.clone(), schema.clone(), page_size, runtime.clone(), None, window, cx)
                            });
                            ws.update(cx, |this, cx| this.add_center_panel(panel, window, cx));
                          }
                        });
                      });
                    })
                    .detach();
                  }
                }),
            ),
        )
    });
  }

  fn open_value_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let value = self
      .selected_cell(cx)
      .map(|(_, v)| v)
      .unwrap_or(Value::Null);
    let raw = crate::copy::cell_text(Some(&value));
    let pretty = serde_json::to_string_pretty(&value).unwrap_or_else(|_| raw.clone());
    let col_name = self.selected_cell(cx).map(|(name, _)| name);
    let values: Vec<Value> = self
      .data
      .rows
      .iter()
      .filter_map(|r| {
        col_name
          .as_ref()
          .and_then(|name| r.get(name).cloned())
          .or_else(|| self.data.columns.first().and_then(|c| r.get(&c.name).cloned()))
      })
      .collect();
    let (min, max, mean, n) = numeric_stats(&values);
    let record_json = self
      .table
      .read(cx)
      .delegate()
      .selected_record()
      .map(|(record, columns)| format_record_json(&record, &columns))
      .unwrap_or_default();
    window.open_sheet_at(Placement::Right, cx, move |sheet, _, cx| {
      let record_json = record_json.clone();
      sheet
        .title(rust_i18n::t!("app.value_viewer").to_string())
        .size(px(420.))
        .child(
          v_flex()
            .gap_3()
            .p_3()
            .child(
              DescriptionList::vertical()
                .columns(1)
                .item(rust_i18n::t!("app.raw").to_string(), raw.clone(), 1)
                .item(rust_i18n::t!("app.json").to_string(), pretty.clone(), 1),
            )
            .child(
              DescriptionList::vertical()
                .columns(1)
                .item(rust_i18n::t!("app.record").to_string(), record_json.clone(), 1),
            )
            .child(
              Button::new("copy-record-json")
                .outline()
                .small()
                .label(rust_i18n::t!("app.copy_record_json").to_string())
                .on_click({
                  let record_json = record_json.clone();
                  move |_, _, cx| {
                    if !record_json.is_empty() {
                      cx.write_to_clipboard(ClipboardItem::new_string(record_json.clone()));
                    }
                  }
                }),
            )
            .child(
              DescriptionList::horizontal()
                .columns(1)
                .item(rust_i18n::t!("app.count").to_string(), n.to_string(), 1)
                .item(
                  rust_i18n::t!("app.min").to_string(),
                  min.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                  1,
                )
                .item(
                  rust_i18n::t!("app.max").to_string(),
                  max.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                  1,
                )
                .item(
                  rust_i18n::t!("app.mean").to_string(),
                  mean.map(|v| format!("{v:.4}")).unwrap_or_else(|| "—".into()),
                  1,
                ),
            )
            .child(
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(rust_i18n::t!("app.value_viewer").to_string()),
            ),
        )
    });
  }
}

impl EventEmitter<PanelEvent> for ResultPanel {}
impl Focusable for ResultPanel {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus.clone()
  }
}
impl BasePanel for ResultPanel {
  fn panel_name(&self) -> &'static str {
    "ResultPanel"
  }

  fn dump(&self, _: &App) -> PanelState {
    let mut state = PanelState::new("ResultPanel");
    state.info = PanelInfo::Panel(json!({
      "title": self.title.to_string(),
      "table": self.table_name,
      "sql": if self.data.source_sql.trim().is_empty() { self.data.sql.clone() } else { self.data.source_sql.clone() },
      "payload": payload_public(&self.payload),
      "schema": self.schema,
    }));
    state
  }
}
impl Panel for ResultPanel {
  fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    self.title.clone()
  }

  fn inner_padding(&self, _: &App) -> bool {
    false
  }
}
impl Render for ResultPanel {
  fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let filter = self.filter_input.read(cx).value().to_string();
    if filter != self.data.filter {
      self.data.filter = filter;
      self.sync_table(cx);
    }
    let table_order = self.table.read(cx).delegate().data.order_by.clone();
    if table_order != self.data.order_by && matches!(self.state, LoadState::Loaded) {
      self.data.order_by = table_order;
      self.sync_order_input = self.table_name.is_some();
      self.data.page = 0;
      self.reload(cx);
    }
    if self.sync_order_input {
      self.sync_order_input = false;
      let value = self.data.order_by.clone().unwrap_or_default();
      self.order_input.update(cx, |state, cx| state.set_value(value, window, cx));
    }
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
      .on_action(cx.listener(|this, _: &ToggleTranspose, _, cx| {
        this.data.transposed = !this.data.transposed;
        this.sync_table(cx);
        cx.notify();
      }))
      .on_action(cx.listener(|this, _: &ToggleCross, _, cx| {
        this.data.transposed = !this.data.transposed;
        this.sync_table(cx);
        cx.notify();
      }))
      .on_action(cx.listener(|this, _: &ToggleBeautify, _, cx| {
        this.data.beautify = !this.data.beautify;
        this.refresh_table_layout(cx);
        cx.notify();
      }))
      .on_action(cx.listener(|this, _: &PinColumnLeft, _, cx| this.pin_menu_column(Some(PinSide::Left), cx)))
      .on_action(cx.listener(|this, _: &PinColumnRight, _, cx| this.pin_menu_column(Some(PinSide::Right), cx)))
      .on_action(cx.listener(|this, _: &UnpinColumn, _, cx| this.pin_menu_column(None, cx)))
      .on_action(cx.listener(|this, _: &ClearPinned, _, cx| this.clear_pinned_columns(cx)))
      .on_action(cx.listener(|this, _: &NextPage, _, cx| {
        this.data.page += 1;
        this.reload(cx);
      }))
      .on_action(cx.listener(|this, _: &PrevPage, _, cx| {
        if this.data.page > 0 {
          this.data.page -= 1;
          this.reload(cx);
        }
      }))
      .on_action(cx.listener(|this, _: &ExportResult, window, cx| this.export_dialog(window, cx)))
      .on_action(cx.listener(|this, _: &FilterByValue, window, cx| this.filter_by_cell(window, cx)))
      .on_action(cx.listener(|this, _: &CopyWhere, _, cx| this.copy_cell_where(cx)))
      .on_action(cx.listener(|this, _: &ProfileColumn, window, cx| this.open_profile(window, cx)))
      .on_action(cx.listener(|this, _: &OpenPivot, window, cx| this.open_pivot(window, cx)))
      .on_action(cx.listener(|this, _: &OpenValueViewer, window, cx| this.open_value_viewer(window, cx)))
      .when(self.table_name.is_some(), |el| {
        let where_terms = read_workspace_snapshot(self.window_id, cx)
          .map(|snapshot| snapshot.where_history)
          .unwrap_or_default();
        let order_terms = read_workspace_snapshot(self.window_id, cx)
          .map(|snapshot| snapshot.order_by_history)
          .unwrap_or_default();
        let view = cx.entity().downgrade();
        el.child(
          h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
              Button::new("where-history")
                .ghost()
                .small()
                .icon(IconName::Search)
                .tooltip(rust_i18n::t!("app.recent_where").to_string())
                .dropdown_menu({
                  let view = view.clone();
                  move |menu, _, _| {
                    let mut menu = menu.label(rust_i18n::t!("app.recent_where").to_string());
                    if where_terms.is_empty() {
                      return menu.item(PopupMenuItem::new(rust_i18n::t!("app.no_recent_where").to_string()).disabled(true));
                    }
                    for term in &where_terms {
                      let view = view.clone();
                      let term = term.clone();
                      menu = menu.item(PopupMenuItem::new(term.clone()).on_click({
                        let view = view.clone();
                        let term = term.clone();
                        move |_, window, cx| {
                          if let Some(panel) = view.upgrade() {
                            panel.update(cx, |this, cx| this.apply_history_term(term.clone(), true, window, cx));
                          }
                        }
                      }));
                    }
                    menu
                  }
                }),
            )
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child("WHERE"))
            .child(div().id("where-clause").flex_1().min_w_0().child(Input::new(&self.where_input).small()))
            .child(
              Button::new("order-history")
                .ghost()
                .small()
                .icon(IconName::ArrowDown)
                .tooltip(rust_i18n::t!("app.recent_order_by").to_string())
                .dropdown_menu({
                  let view = view.clone();
                  move |menu, _, _| {
                    let mut menu = menu.label(rust_i18n::t!("app.recent_order_by").to_string());
                    if order_terms.is_empty() {
                      return menu.item(PopupMenuItem::new(rust_i18n::t!("app.no_recent_order_by").to_string()).disabled(true));
                    }
                    for term in &order_terms {
                      let view = view.clone();
                      let term = term.clone();
                      menu = menu.item(PopupMenuItem::new(term.clone()).on_click({
                        let view = view.clone();
                        let term = term.clone();
                        move |_, window, cx| {
                          if let Some(panel) = view.upgrade() {
                            panel.update(cx, |this, cx| this.apply_history_term(term.clone(), false, window, cx));
                          }
                        }
                      }));
                    }
                    menu
                  }
                }),
            )
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child("ORDER BY"))
            .child(div().id("order-clause").flex_1().min_w_0().child(Input::new(&self.order_input).small()))
            .child(
              Button::new("apply-clauses")
                .ghost()
                .small()
                .label(rust_i18n::t!("app.apply").to_string())
                .on_click(cx.listener(|this, _, _, cx| this.apply_table_clauses(cx))),
            ),
        )
      })
      .child({
        let view = cx.entity().downgrade();
        let pages = total_pages(
          self.data.total,
          self.data.page_size,
          self.data.rows.len(),
          self.data.page,
        );
        let elapsed = self
          .data
          .elapsed_ms
          .map(|ms| format!("{ms} ms"))
          .unwrap_or_else(|| "—".into());
        let pid = cx.entity_id();
        let row_count = self.row_count;
        Toolbar::new(("result-toolbar", pid))
          .when(self.table_name.is_some(), |toolbar| {
            toolbar.content(
              div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(match row_count {
                  Some(count) => format!("{}: {count}", rust_i18n::t!("app.row_count")),
                  None => rust_i18n::t!("app.row_count").to_string(),
                }),
            )
          })
          .child(
            Pagination::new(("result-pages", pid))
              .compact()
              .small()
              .current_page(self.data.page + 1)
              .total_pages(pages)
              .on_click({
                let view = view.clone();
                move |page, _, cx| {
                  if let Some(panel) = view.upgrade() {
                    panel.update(cx, |this, cx| {
                      this.data.page = page.saturating_sub(1);
                      this.reload(cx);
                    });
                  }
                }
              }),
          )
          .content({
            let view = view.clone();
            let current = self.data.page_size.to_string();
            Button::new(("page-size", pid))
              .ghost()
              .small()
              .label(current)
              .tooltip(rust_i18n::t!("app.page_size").to_string())
              .dropdown_menu({
                let view = view.clone();
                move |menu, _, _| {
                  let mut menu = menu.label(rust_i18n::t!("app.page_size").to_string());
                  for size in [100usize, 500, 1000, 5000] {
                    let view = view.clone();
                    menu = menu.item(PopupMenuItem::new(size.to_string()).on_click({
                      let view = view.clone();
                      move |_, _, cx| {
                        if let Some(panel) = view.upgrade() {
                          panel.update(cx, |this, cx| this.set_page_size(size, cx));
                        }
                      }
                    }));
                  }
                  menu
                }
              })
          })
          .content(
            div()
              .text_sm()
              .text_color(cx.theme().muted_foreground)
              .child(format!(
                "{} · {}",
                format!(
                  "{} {}",
                  self.data.total.max(self.data.rows.len()),
                  rust_i18n::t!("app.rows")
                ),
                elapsed
              )),
          )
          .content(
            div()
              .w_64()
              .child(Input::new(&self.filter_input).small()),
          )
          .child(
            Button::new(("apply-where", pid))
              .ghost()
              .icon(IconName::Search)
              .tooltip(rust_i18n::t!("app.apply_where").to_string())
              .on_click(cx.listener(|this, _, _, cx| this.apply_filter_where(cx))),
          )
          .child(
            Button::new(("refresh-result", pid))
              .ghost()
              .icon(IconName::RotateCw)
              .tooltip(rust_i18n::t!("app.refresh").to_string())
              .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
          )
          .content(
            Button::new(("float-precision", pid))
              .ghost()
              .small()
              .selected(self.data.beautify)
              .label(rust_i18n::t!("app.float_precision").to_string())
              .tooltip(rust_i18n::t!("app.float_precision").to_string())
              .dropdown_menu({
                let view = view.clone();
                let window_id = self.window_id;
                let precision = read_workspace_snapshot(self.window_id, cx)
                  .map(|snapshot| snapshot.settings.precision)
                  .unwrap_or(crate::grid_layout::DEFAULT_PRECISION);
                move |menu, _, _| {
                  let mut menu = menu.label(rust_i18n::t!("app.float_precision").to_string());
                  let view_toggle = view.clone();
                  menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.toggle_beautify").to_string()).on_click({
                    let view = view_toggle.clone();
                    move |_, _, cx| {
                      if let Some(panel) = view.upgrade() {
                        panel.update(cx, |this, cx| {
                          this.data.beautify = !this.data.beautify;
                          this.refresh_table_layout(cx);
                          cx.notify();
                        });
                      }
                    }
                  }));
                  for digits in 0u8..=8 {
                    let view = view.clone();
                    let label = if digits == precision {
                      format!("✓ {digits}")
                    } else {
                      digits.to_string()
                    };
                    menu = menu.item(PopupMenuItem::new(label).on_click({
                      let view = view.clone();
                      move |_, _, cx| {
                        if let Some(panel) = view.upgrade() {
                          panel.update(cx, |this, cx| {
                            this.data.beautify = true;
                            this.refresh_table_layout(cx);
                            cx.notify();
                          });
                        }
                        defer_workspace(window_id, cx, move |ws, cx| {
                          ws.settings.precision = digits;
                          ws.persist_all_and_sync(cx);
                          cx.refresh_windows();
                          cx.notify();
                        });
                      }
                    }));
                  }
                  menu
                }
              }),
          )
          .content(div().flex_1())
          .child(
            Button::new(("copy-result", pid))
              .ghost()
              .icon(IconName::Copy)
              .tooltip(rust_i18n::t!("app.copy").to_string())
              .on_click(cx.listener(|this, _, _, cx| this.copy(CopyFormat::Text, cx))),
          )
          .child(
            Button::new(("hidden-cols", pid))
              .ghost()
              .icon(IconName::Eye)
              .tooltip(rust_i18n::t!("app.hidden_columns").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.open_hidden_columns(window, cx))),
          )
          .child(
            Button::new(("computed-cols", pid))
              .ghost()
              .icon(IconName::Plus)
              .tooltip(rust_i18n::t!("app.computed_columns").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.open_computed_dialog(window, cx))),
          )
          .child(
            Button::new(("cross-layout", pid))
              .ghost()
              .selected(self.data.transposed)
              .icon(IconName::LayoutDashboard)
              .tooltip(rust_i18n::t!("app.cross").to_string())
              .on_click(cx.listener(|this, _, _, cx| {
                this.data.transposed = !this.data.transposed;
                this.sync_table(cx);
                cx.notify();
              })),
          )
          .child(
            Button::new(("transpose", pid))
              .ghost()
              .selected(self.data.transposed)
              .icon(IconName::Replace)
              .tooltip(rust_i18n::t!("app.transpose").to_string())
              .on_click(cx.listener(|this, _, _, cx| {
                this.data.transposed = !this.data.transposed;
                this.sync_table(cx);
                cx.notify();
              })),
          )
          .child(
            Button::new(("pivot", pid))
              .ghost()
              .icon(IconName::LayoutDashboard)
              .tooltip(rust_i18n::t!("app.pivot").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.open_pivot(window, cx))),
          )
          .child(
            Button::new(("show-sql", pid))
              .ghost()
              .icon(IconName::FileText)
              .tooltip(rust_i18n::t!("app.show_sql").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.show_sql_dialog(window, cx))),
          )
          .child(
            Button::new(("profile", pid))
              .ghost()
              .icon(IconName::ChartPie)
              .tooltip(rust_i18n::t!("app.profile").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.open_profile(window, cx))),
          )
          .child(
            Button::new(("value-viewer", pid))
              .ghost()
              .icon(IconName::Inspector)
              .tooltip(rust_i18n::t!("app.value_viewer").to_string())
              .on_click(cx.listener(|this, _, window, cx| this.open_value_viewer(window, cx))),
          )
          .when(self.can_export(), |toolbar| {
            toolbar.child(
              Button::new(("export", pid))
                .ghost()
                .icon(IconName::File)
                .tooltip(rust_i18n::t!("app.export").to_string())
                .on_click(cx.listener(|this, _, window, cx| this.export_dialog(window, cx))),
            )
          })
      })
      .child(match &self.state {
        LoadState::Loading => div()
          .flex_1()
          .items_center()
          .justify_center()
          .child(
            Empty::new().header(
              EmptyHeader::new()
                .title(EmptyTitle::new().child(rust_i18n::t!("app.loading").to_string())),
            ),
          )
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
        LoadState::Loaded if self.data.rows.is_empty() => div()
          .flex_1()
          .items_center()
          .justify_center()
          .child(
            Empty::new().header(
              EmptyHeader::new()
                .title(EmptyTitle::new().child(rust_i18n::t!("app.no_rows").to_string())),
            ),
          )
          .into_any_element(),
        _ => div()
          .flex_1()
          .min_h_0()
          .min_w_0()
          .context_menu(|menu, _, _| {
            menu
              .menu(rust_i18n::t!("app.filter_by_value").to_string(), Box::new(FilterByValue))
              .menu(rust_i18n::t!("app.copy_where").to_string(), Box::new(CopyWhere))
              .separator()
              .menu(rust_i18n::t!("app.copy").to_string(), Box::new(CopyText))
              .menu(rust_i18n::t!("app.copy_csv").to_string(), Box::new(CopyCsv))
              .menu(rust_i18n::t!("app.copy_tsv").to_string(), Box::new(CopyTsv))
              .menu(rust_i18n::t!("app.copy_markdown").to_string(), Box::new(CopyMarkdown))
              .menu(rust_i18n::t!("app.copy_json").to_string(), Box::new(CopyJson))
              .menu(rust_i18n::t!("app.copy_html").to_string(), Box::new(CopyHtml))
              .separator()
              .menu(rust_i18n::t!("app.pin_left").to_string(), Box::new(PinColumnLeft))
              .menu(rust_i18n::t!("app.pin_right").to_string(), Box::new(PinColumnRight))
              .menu(rust_i18n::t!("app.unpin_column").to_string(), Box::new(UnpinColumn))
              .menu(rust_i18n::t!("app.clear_pinned").to_string(), Box::new(ClearPinned))
              .separator()
              .menu(rust_i18n::t!("app.cross").to_string(), Box::new(ToggleCross))
              .menu(rust_i18n::t!("app.transpose").to_string(), Box::new(ToggleTranspose))
              .menu(rust_i18n::t!("app.profile").to_string(), Box::new(ProfileColumn))
              .menu(rust_i18n::t!("app.pivot").to_string(), Box::new(OpenPivot))
              .menu(rust_i18n::t!("app.value_viewer").to_string(), Box::new(OpenValueViewer))
              .menu(rust_i18n::t!("app.export").to_string(), Box::new(ExportResult))
          })
          .child(DataTable::new(&self.table).small().stripe(true).bordered(false))
          .into_any_element(),
      })
  }
}

fn parquet_compression_level(format: &str, compression: &str, level: Option<i32>) -> Option<i32> {
  if format != "parquet" {
    return None;
  }
  if !matches!(compression, "zstd" | "gzip" | "brotli") {
    return None;
  }
  let level = level.unwrap_or(3);
  let (min, max) = match compression {
    "zstd" => (1, 22),
    "gzip" => (0, 9),
    _ => (0, 11),
  };
  Some(level.clamp(min, max))
}

#[cfg(test)]
mod export_tests {
  use super::parquet_compression_level;

  #[test]
  fn parquet_level_is_passed_for_supported_codecs() {
    assert_eq!(parquet_compression_level("parquet", "zstd", Some(7)), Some(7));
    assert_eq!(parquet_compression_level("parquet", "gzip", Some(99)), Some(9));
    assert_eq!(parquet_compression_level("parquet", "snappy", Some(3)), None);
    assert_eq!(parquet_compression_level("csv", "zstd", Some(3)), None);
  }
}
