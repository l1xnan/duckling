use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::component::menu::{ContextMenuExt, PopupMenu};
use gpui_kit::component::table::{Column, ColumnFixed, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{Map, Value};

use crate::actions::{
  ClearPinned, CopyCsv, CopyHtml, CopyJson, CopyMarkdown, CopyText, CopyTsv, CopyWhere, ExportResult,
  FilterByValue, OpenPivot, OpenValueViewer, PinColumnLeft, PinColumnRight, ProfileColumn,
  ToggleTranspose, UnpinColumn,
};
use crate::copy::cell_text;
use crate::grid_layout::{
  clamp_col_width, estimate_column_width, format_grid_cell, is_numeric_type, ordered_columns,
  pin_side_of, resolved_column_width, selection_stats, transpose_projection, LayoutColumn, PinSide,
  FIELD_COL, MAX_COL_WIDTH, MAX_ROW_NUMBER_WIDTH, MIN_COL_WIDTH, MIN_ROW_NUMBER_WIDTH, ROW_NUMBER_COL,
};
use crate::model::GridData;

fn table_font(cx: &App) -> (SharedString, f32) {
  crate::workspace::current_workspace_snapshot(cx)
    .map(|snapshot| {
      (
        snapshot.settings.table_font_family.clone().into(),
        snapshot.settings.table_font_size.clamp(8.0, 32.0),
      )
    })
    .unwrap_or_else(|| ("Consolas".into(), 12.0))
}

fn table_precision(cx: &App) -> u8 {
  crate::workspace::current_workspace_snapshot(cx)
    .map(|snapshot| crate::grid_layout::clamp_precision(snapshot.settings.precision))
    .unwrap_or(crate::grid_layout::DEFAULT_PRECISION)
}

fn table_cell_padding() -> Edges<Pixels> {
  Size::Small.table_cell_padding()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRange {
  pub r0: usize,
  pub c0: usize,
  pub r1: usize,
  pub c1: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridBodyMenu {
  Result,
  Copy,
}

struct DisplayCache {
  stamp: DisplayStamp,
  rows: Vec<Vec<String>>,
  columns: Vec<Column>,
}

#[derive(Clone, PartialEq)]
struct DisplayStamp {
  precision: u8,
  beautify: bool,
  transposed: bool,
  filter: String,
  page: usize,
  page_size: usize,
  order_by: Option<String>,
  hidden: Vec<String>,
  pinned_left: Vec<String>,
  pinned_right: Vec<String>,
  column_widths: HashMap<String, f32>,
  columns: Vec<(String, String)>,
  row_count: usize,
  row_stamp: u64,
}

pub struct GridDelegate {
  pub data: GridData,
  dialect: String,
  anchor: Option<(usize, usize)>,
  focus: Option<(usize, usize)>,
  dragging: bool,
  header_menu_col: Option<usize>,
  menu_cell: Option<(usize, usize)>,
  body_menu: GridBodyMenu,
  display_cache: RefCell<Option<DisplayCache>>,
  display_builds: std::cell::Cell<usize>,
}

impl GridDelegate {
  pub fn new(data: GridData, dialect: impl Into<String>) -> Self {
    Self {
      data,
      dialect: dialect.into(),
      anchor: None,
      focus: None,
      dragging: false,
      header_menu_col: None,
      menu_cell: None,
      body_menu: GridBodyMenu::Result,
      display_cache: RefCell::new(None),
      display_builds: std::cell::Cell::new(0),
    }
  }

  pub fn copy_menu_only(&mut self) {
    self.body_menu = GridBodyMenu::Copy;
  }

  pub fn clear_selection(&mut self) {
    self.anchor = None;
    self.focus = None;
    self.dragging = false;
    self.menu_cell = None;
  }

  pub fn prepare_body_menu(&mut self, row_ix: usize, col_ix: usize) {
    self.header_menu_col = None;
    self.menu_cell = Some((row_ix, col_ix));
    self.dragging = false;
    let (anchor, focus) =
      crate::grid_layout::selection_for_context_click(self.anchor, self.focus, row_ix, col_ix);
    self.anchor = Some(anchor);
    self.focus = Some(focus);
  }

  pub fn menu_target_cell(&self) -> Option<(usize, usize)> {
    self.menu_cell.or(self.focus).or(self.anchor)
  }

  pub fn selection(&self) -> Option<CellRange> {
    let (ar, ac) = self.anchor?;
    let (fr, fc) = self.focus.unwrap_or((ar, ac));
    Some(CellRange {
      r0: ar.min(fr),
      c0: ac.min(fc),
      r1: ar.max(fr),
      c1: ac.max(fc),
    })
  }

  fn in_selection(&self, row_ix: usize, col_ix: usize) -> bool {
    self.selection().is_some_and(|range| {
      row_ix >= range.r0 && row_ix <= range.r1 && col_ix >= range.c0 && col_ix <= range.c1
    })
  }

  pub fn layout_columns(&self) -> Vec<LayoutColumn> {
    self
      .data
      .visible_columns()
      .into_iter()
      .map(|c| LayoutColumn {
        name: c.name,
        r#type: c.r#type,
      })
      .collect()
  }

  pub fn ordered_data_columns(&self) -> Vec<crate::grid_layout::OrderedColumn> {
    ordered_columns(
      &self.layout_columns(),
      &self.data.pinned_left,
      &self.data.pinned_right,
    )
  }

  fn type_map(&self) -> HashMap<String, String> {
    self
      .data
      .columns
      .iter()
      .map(|c| (c.name.clone(), c.r#type.clone()))
      .collect()
  }

  fn display_text(&self, value: Option<&Value>, type_name: &str, precision: u8) -> String {
    format_grid_cell(value, type_name, self.data.beautify, precision)
  }

  pub fn selected_copy(&self) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let range = self.selection()?;
    if self.data.transposed {
      return self.selected_copy_transposed(range);
    }
    let columns = self.ordered_data_columns();
    let rows = self.data.filtered_rows();
    let col_ixs: Vec<usize> = (range.c0..=range.c1)
      .filter(|col_ix| *col_ix > 0)
      .collect();
    let cols = col_ixs
      .iter()
      .filter_map(|col_ix| columns.get(col_ix - 1).map(|col| col.name.clone()))
      .collect::<Vec<_>>();
    if cols.is_empty() {
      return None;
    }
    let matrix = (range.r0..=range.r1)
      .filter_map(|row_ix| {
        rows.get(row_ix).map(|row| {
          cols
            .iter()
            .map(|name| cell_text(row.get(name)))
            .collect::<Vec<_>>()
        })
      })
      .collect::<Vec<_>>();
    Some((cols, matrix))
  }

  fn selected_copy_transposed(&self, range: CellRange) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let fields = self.ordered_data_columns();
    let rows = self.data.filtered_rows();
    let mut headers = Vec::new();
    let mut matrix = Vec::new();
    for col_ix in range.c0..=range.c1 {
      if col_ix == 0 {
        headers.push(FIELD_COL.to_string());
      } else if let Some(record_ix) = col_ix.checked_sub(1) {
        if record_ix < rows.len() {
          headers.push((record_ix + 1).to_string());
        }
      }
    }
    if headers.is_empty() {
      return None;
    }
    for row_ix in range.r0..=range.r1 {
      let Some(field) = fields.get(row_ix) else {
        continue;
      };
      let mut line = Vec::new();
      for col_ix in range.c0..=range.c1 {
        if col_ix == 0 {
          line.push(field.name.clone());
        } else if let Some(record) = col_ix.checked_sub(1).and_then(|ix| rows.get(ix)) {
          line.push(cell_text(record.get(&field.name)));
        }
      }
      matrix.push(line);
    }
    Some((headers, matrix))
  }

  fn row_number_offset(&self) -> usize {
    self.data.page.saturating_mul(self.data.page_size.max(1))
  }

  fn display_stamp(&self, precision: u8) -> DisplayStamp {
    DisplayStamp {
      precision,
      beautify: self.data.beautify,
      transposed: self.data.transposed,
      filter: self.data.filter.clone(),
      page: self.data.page,
      page_size: self.data.page_size,
      order_by: self.data.order_by.clone(),
      hidden: self.data.hidden.clone(),
      pinned_left: self.data.pinned_left.clone(),
      pinned_right: self.data.pinned_right.clone(),
      column_widths: self.data.column_widths.clone(),
      columns: self
        .data
        .columns
        .iter()
        .map(|col| (col.name.clone(), col.r#type.clone()))
        .collect(),
      row_count: self.data.rows.len(),
      row_stamp: stamp_rows(&self.data.rows),
    }
  }

  fn ensure_display(&self, precision: u8) {
    let stamp = self.display_stamp(precision);
    let fresh = self
      .display_cache
      .borrow()
      .as_ref()
      .is_some_and(|cache| cache.stamp == stamp);
    if fresh {
      return;
    }
    let rows = self.build_display_rows(precision);
    let columns = self.build_display_columns(precision);
    self.display_builds.set(self.display_builds.get() + 1);
    *self.display_cache.borrow_mut() = Some(DisplayCache { stamp, rows, columns });
  }

  fn cached_rows(&self, precision: u8) -> std::cell::Ref<'_, Vec<Vec<String>>> {
    self.ensure_display(precision);
    std::cell::Ref::map(self.display_cache.borrow(), |cache| {
      &cache.as_ref().expect("display cache").rows
    })
  }

  fn cached_columns(&self, precision: u8) -> std::cell::Ref<'_, Vec<Column>> {
    self.ensure_display(precision);
    std::cell::Ref::map(self.display_cache.borrow(), |cache| {
      &cache.as_ref().expect("display cache").columns
    })
  }

  fn build_display_rows(&self, precision: u8) -> Vec<Vec<String>> {
    let cols = self.ordered_data_columns();
    let rows = self.data.filtered_rows();
    if self.data.transposed {
      let names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
      return transpose_projection(&names, &rows, self.data.beautify, precision, &self.type_map()).1;
    }
    let offset = self.row_number_offset();
    rows
      .into_iter()
      .enumerate()
      .map(|(ix, row)| {
        let mut line = vec![(offset + ix + 1).to_string()];
        line.extend(cols.iter().map(|c| self.display_text(row.get(&c.name), &c.r#type, precision)));
        line
      })
      .collect()
  }

  fn sample_texts(&self, name: &str, type_name: &str, precision: u8) -> Vec<String> {
    self
      .data
      .filtered_rows()
      .into_iter()
      .take(40)
      .map(|row| self.display_text(row.get(name), type_name, precision))
      .collect()
  }

  fn build_display_columns(&self, precision: u8) -> Vec<Column> {
    if self.data.transposed {
      let rows = self.data.filtered_rows();
      let field_width = resolved_column_width(
        FIELD_COL,
        "Field",
        &self
          .ordered_data_columns()
          .iter()
          .map(|c| c.name.clone())
          .collect::<Vec<_>>(),
        &self.data.column_widths,
      );
      let mut cols = vec![Column::new(FIELD_COL, "Field")
        .width(field_width)
        .min_width(MIN_COL_WIDTH)
        .max_width(MAX_COL_WIDTH)
        .fixed(ColumnFixed::Left)
        .movable(false)
        .p_0()];
      for (i, _) in rows.iter().enumerate() {
        let key = format!("r{i}");
        let width = resolved_column_width(&key, &format!("{}", i + 1), &[], &self.data.column_widths);
        cols.push(
          Column::new(key, format!("{}", i + 1))
            .width(width)
            .min_width(MIN_COL_WIDTH)
            .max_width(MAX_COL_WIDTH)
            .movable(false)
            .p_0(),
        );
      }
      return cols;
    }
    let row_width = resolved_column_width(ROW_NUMBER_COL, ROW_NUMBER_COL, &[], &self.data.column_widths);
    let mut cols = vec![Column::new(ROW_NUMBER_COL, ROW_NUMBER_COL)
      .width(row_width)
      .min_width(MIN_ROW_NUMBER_WIDTH)
      .max_width(MAX_ROW_NUMBER_WIDTH)
      .fixed(ColumnFixed::Left)
      .text_right()
      .resizable(true)
      .movable(false)
      .p_0()];
    cols.extend(self.ordered_data_columns().into_iter().map(|c| {
      let samples = self.sample_texts(&c.name, &c.r#type, precision);
      let width = if self.data.column_widths.contains_key(&c.name) {
        resolved_column_width(&c.name, &c.name, &samples, &self.data.column_widths)
      } else {
        estimate_column_width(&c.name, &samples)
      };
      let mut col = Column::new(c.name.clone(), c.name.clone())
        .width(width)
        .min_width(MIN_COL_WIDTH)
        .max_width(MAX_COL_WIDTH)
        .sortable()
        .movable(false)
        .p_0();
      if is_numeric_type(&c.r#type) {
        col = col.text_right();
      }
      match c.pin {
        Some(PinSide::Left) => col = col.fixed_left(),
        Some(PinSide::Right) => col = col.fixed_right(),
        None => {}
      }
      col
    }));
    cols
  }

  fn data_col_ix(&self, col_ix: usize) -> Option<usize> {
    if self.data.transposed {
      return Some(col_ix);
    }
    col_ix.checked_sub(1)
  }

  pub fn column_name_at(&self, col_ix: usize) -> Option<String> {
    if self.data.transposed {
      if col_ix == 0 {
        return Some(FIELD_COL.to_string());
      }
      return None;
    }
    if col_ix == 0 {
      return Some(ROW_NUMBER_COL.to_string());
    }
    self
      .ordered_data_columns()
      .get(col_ix - 1)
      .map(|c| c.name.clone())
  }

  pub fn cell_value(&self, row_ix: usize, col_ix: usize) -> Option<(String, Value)> {
    if self.data.transposed {
      let fields = self.ordered_data_columns();
      let rows = self.data.filtered_rows();
      let field = fields.get(row_ix)?;
      if col_ix == 0 {
        return Some((field.name.clone(), Value::String(field.name.clone())));
      }
      let record = rows.get(col_ix - 1)?;
      return Some((
        field.name.clone(),
        record.get(&field.name).cloned().unwrap_or(Value::Null),
      ));
    }
    let data_ix = self.data_col_ix(col_ix)?;
    let cols = self.ordered_data_columns();
    let rows = self.data.filtered_rows();
    let col = cols.get(data_ix)?;
    let row = rows.get(row_ix)?;
    Some((
      col.name.clone(),
      row.get(&col.name).cloned().unwrap_or(Value::Null),
    ))
  }

  pub fn selected_record(&self) -> Option<(Map<String, Value>, Vec<String>)> {
    let columns: Vec<String> = self
      .data
      .visible_columns()
      .into_iter()
      .map(|c| c.name)
      .collect();
    if self.data.transposed {
      let (_, col_ix) = self.focus.or(self.anchor)?;
      let record_ix = col_ix.checked_sub(1)?;
      let row = (*self.data.filtered_rows().get(record_ix)?).clone();
      return Some((row, columns));
    }
    let (row_ix, _) = self.focus.or(self.anchor)?;
    let row = (*self.data.filtered_rows().get(row_ix)?).clone();
    Some((row, columns))
  }

  pub fn selection_values(&self) -> Vec<Value> {
    let Some(range) = self.selection() else {
      return Vec::new();
    };
    let mut values = Vec::new();
    for row_ix in range.r0..=range.r1 {
      for col_ix in range.c0..=range.c1 {
        if !self.data.transposed && col_ix == 0 {
          continue;
        }
        if self.data.transposed && col_ix == 0 {
          continue;
        }
        if let Some((_, value)) = self.cell_value(row_ix, col_ix) {
          values.push(value);
        }
      }
    }
    values
  }

  pub fn current_selection_stats(&self) -> crate::grid_layout::SelectionStats {
    let values = self.selection_values();
    let refs: Vec<Option<&Value>> = values.iter().map(Some).collect();
    selection_stats(&refs)
  }

  pub fn apply_widths(&mut self, widths: &[Pixels], precision: u8) {
    let columns = self.cached_columns(precision).clone();
    for (ix, width) in widths.iter().enumerate() {
      let Some(col) = columns.get(ix) else {
        continue;
      };
      let px = f32::from(*width);
      self
        .data
        .column_widths
        .insert(col.key.to_string(), clamp_col_width(px, col.key.as_ref() == ROW_NUMBER_COL));
    }
  }

  pub fn pin_named(&mut self, name: &str, side: PinSide) {
    crate::grid_layout::pin_column(
      &mut self.data.pinned_left,
      &mut self.data.pinned_right,
      name,
      side,
    );
  }

  pub fn unpin_named(&mut self, name: &str) {
    crate::grid_layout::unpin_column(&mut self.data.pinned_left, &mut self.data.pinned_right, name);
  }

  pub fn clear_pins(&mut self) {
    crate::grid_layout::clear_pinned(&mut self.data.pinned_left, &mut self.data.pinned_right);
  }

  fn menu_column_name(&self) -> Option<String> {
    if let Some(col_ix) = self.header_menu_col {
      return self.column_name_at(col_ix).filter(|name| name != ROW_NUMBER_COL && name != FIELD_COL);
    }
    let (_, col_ix) = self.focus.or(self.anchor)?;
    self
      .column_name_at(col_ix)
      .filter(|name| name != ROW_NUMBER_COL && name != FIELD_COL)
  }
}

impl TableDelegate for GridDelegate {
  fn columns_count(&self, cx: &App) -> usize {
    self.cached_columns(table_precision(cx)).len()
  }

  fn rows_count(&self, cx: &App) -> usize {
    self.cached_rows(table_precision(cx)).len()
  }

  fn column(&self, col_ix: usize, cx: &App) -> Column {
    self
      .cached_columns(table_precision(cx))
      .get(col_ix)
      .cloned()
      .unwrap_or_else(|| Column::new("x", ""))
  }

  fn fit_column(
    &mut self,
    col_ix: usize,
    _: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> Option<Pixels> {
    let precision = table_precision(cx);
    let (_, size) = table_font(cx);
    let columns = self.cached_columns(precision);
    let col = columns.get(col_ix)?;
    if self.data.transposed {
      let rows = self.cached_rows(precision);
      let mut longest = col.name.chars().count();
      for row in rows.iter().take(80) {
        if let Some(text) = row.get(col_ix) {
          longest = longest.max(text.chars().count());
        }
      }
      return Some(px((longest as f32) * size * 0.62 + 16.0));
    }
    if col_ix == 0 {
      let rows = self.cached_rows(precision);
      let longest = rows
        .iter()
        .filter_map(|row| row.first())
        .map(|text| text.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
      return Some(px((longest as f32) * size * 0.62 + 16.0));
    }
    let name = col.key.to_string();
    let type_name = self
      .ordered_data_columns()
      .iter()
      .find(|c| c.name == name)
      .map(|c| c.r#type.clone())
      .unwrap_or_default();
    let samples = self.sample_texts(&name, &type_name, precision);
    let mut longest = name.chars().count();
    for sample in samples {
      longest = longest.max(sample.chars().count());
    }
    Some(px((longest as f32) * size * 0.62 + 16.0))
  }

  fn render_td(
    &mut self,
    row_ix: usize,
    col_ix: usize,
    _: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    let precision = table_precision(cx);
    let text = self
      .cached_rows(precision)
      .get(row_ix)
      .and_then(|r| r.get(col_ix))
      .cloned()
      .unwrap_or_default();
    let (family, size) = table_font(cx);
    let selected = self.in_selection(row_ix, col_ix);
    let pad = table_cell_padding();
    div()
      .id((
        SharedString::from(format!("grid-cell-{}", cx.entity_id())),
        row_ix * 10_000 + col_ix,
      ))
      .w_full()
      .h_full()
      .pl(pad.left)
      .pr(pad.right)
      .pt(pad.top)
      .pb(pad.bottom)
      .overflow_hidden()
      .whitespace_nowrap()
      .text_ellipsis()
      .font_family(family)
      .text_size(px(size))
      .text_color(cx.theme().foreground)
      .when(selected, |this| this.bg(cx.theme().selection))
      .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _, _, cx| {
          let delegate = this.delegate_mut();
          delegate.anchor = Some((row_ix, col_ix));
          delegate.focus = Some((row_ix, col_ix));
          delegate.dragging = true;
          delegate.header_menu_col = None;
          delegate.menu_cell = None;
          cx.notify();
        }),
      )
      .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, _, _, cx| {
          this.delegate_mut().prepare_body_menu(row_ix, col_ix);
          cx.notify();
        }),
      )
      .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
        if !this.delegate().dragging {
          return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
          this.delegate_mut().dragging = false;
          cx.notify();
          return;
        }
        if this.delegate().focus != Some((row_ix, col_ix)) {
          this.delegate_mut().focus = Some((row_ix, col_ix));
          cx.notify();
        }
      }))
      .on_mouse_up(
        MouseButton::Left,
        cx.listener(|this, _, _, cx| {
          if this.delegate().dragging {
            this.delegate_mut().dragging = false;
            cx.notify();
          }
        }),
      )
      .child(text)
      .context_menu({
        let result_actions = self.body_menu == GridBodyMenu::Result;
        move |menu, _, _| grid_body_menu(menu, result_actions)
      })
  }

  fn render_th(
    &mut self,
    col_ix: usize,
    _: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    let (family, size) = table_font(cx);
    let pad = table_cell_padding();
    let name = self.column(col_ix, cx).name;
    let pin = self
      .column_name_at(col_ix)
      .and_then(|col| pin_side_of(&self.data.pinned_left, &self.data.pinned_right, &col));
    let marker = match pin {
      Some(PinSide::Left) => "⇤ ",
      Some(PinSide::Right) => "⇥ ",
      None => "",
    };
    let can_pin = self
      .column_name_at(col_ix)
      .is_some_and(|col| col != ROW_NUMBER_COL && col != FIELD_COL)
      && !self.data.transposed;
    let header = div()
      .id(("grid-header", col_ix))
      .w_full()
      .h_full()
      .pl(pad.left)
      .pr(pad.right)
      .flex()
      .items_center()
      .gap_1()
      .font_family(family)
      .text_size(px(size))
      .when(pin.is_some(), |this| this.text_color(cx.theme().accent_foreground))
      .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, _, _, cx| {
          this.delegate_mut().header_menu_col = Some(col_ix);
          cx.notify();
        }),
      )
      .child(format!("{marker}{name}"));
    if can_pin {
      header
        .context_menu(move |menu, _, _| {
          menu
            .menu(rust_i18n::t!("app.pin_left").to_string(), Box::new(PinColumnLeft))
            .menu(rust_i18n::t!("app.pin_right").to_string(), Box::new(PinColumnRight))
            .menu(rust_i18n::t!("app.unpin_column").to_string(), Box::new(UnpinColumn))
            .separator()
            .menu(rust_i18n::t!("app.clear_pinned").to_string(), Box::new(ClearPinned))
        })
        .into_any_element()
    } else {
      header.into_any_element()
    }
  }

  fn perform_sort(
    &mut self,
    col_ix: usize,
    sort: gpui_kit::component::table::ColumnSort,
    _: &mut Window,
    _: &mut Context<TableState<Self>>,
  ) {
    if self.data.transposed {
      return;
    }
    let Some(data_ix) = self.data_col_ix(col_ix) else {
      return;
    };
    let cols = self.ordered_data_columns();
    let Some(col) = cols.get(data_ix) else {
      return;
    };
    let key = col.name.clone();
    match sort {
      gpui_kit::component::table::ColumnSort::Ascending => {
        self.data.order_by = Some(format!("{} ASC", crate::sql::quote_ident_for(&key, &self.dialect)));
        self.data.rows.sort_by(|a, b| {
          cell_text(a.get(&key)).cmp(&cell_text(b.get(&key)))
        });
      }
      gpui_kit::component::table::ColumnSort::Descending => {
        self.data.order_by = Some(format!("{} DESC", crate::sql::quote_ident_for(&key, &self.dialect)));
        self.data.rows.sort_by(|a, b| {
          cell_text(b.get(&key)).cmp(&cell_text(a.get(&key)))
        });
      }
      gpui_kit::component::table::ColumnSort::Default => {
        self.data.order_by = None;
      }
    }
  }

  fn context_menu(
    &mut self,
    _row_ix: usize,
    menu: PopupMenu,
    _: &mut Window,
    _: &mut Context<TableState<Self>>,
  ) -> PopupMenu {
    grid_body_menu(menu, self.body_menu == GridBodyMenu::Result)
  }
}

fn grid_body_menu(menu: PopupMenu, result_actions: bool) -> PopupMenu {
  let menu = if result_actions {
    menu
      .menu(rust_i18n::t!("app.filter_by_value").to_string(), Box::new(FilterByValue))
      .menu(rust_i18n::t!("app.copy_where").to_string(), Box::new(CopyWhere))
      .separator()
  } else {
    menu
  };
  let menu = menu
    .menu(rust_i18n::t!("app.copy").to_string(), Box::new(CopyText))
    .menu(rust_i18n::t!("app.copy_csv").to_string(), Box::new(CopyCsv))
    .menu(rust_i18n::t!("app.copy_tsv").to_string(), Box::new(CopyTsv))
    .menu(rust_i18n::t!("app.copy_markdown").to_string(), Box::new(CopyMarkdown))
    .menu(rust_i18n::t!("app.copy_json").to_string(), Box::new(CopyJson))
    .menu(rust_i18n::t!("app.copy_html").to_string(), Box::new(CopyHtml));
  if !result_actions {
    return menu;
  }
  menu
    .separator()
    .menu(rust_i18n::t!("app.pin_left").to_string(), Box::new(PinColumnLeft))
    .menu(rust_i18n::t!("app.pin_right").to_string(), Box::new(PinColumnRight))
    .menu(rust_i18n::t!("app.unpin_column").to_string(), Box::new(UnpinColumn))
    .menu(rust_i18n::t!("app.clear_pinned").to_string(), Box::new(ClearPinned))
    .separator()
    .menu(rust_i18n::t!("app.transpose").to_string(), Box::new(ToggleTranspose))
    .menu(rust_i18n::t!("app.profile").to_string(), Box::new(ProfileColumn))
    .menu(rust_i18n::t!("app.pivot").to_string(), Box::new(OpenPivot))
    .menu(rust_i18n::t!("app.value_viewer").to_string(), Box::new(OpenValueViewer))
    .menu(rust_i18n::t!("app.export").to_string(), Box::new(ExportResult))
}

pub fn maps_to_matrix(columns: &[String], rows: &[Map<String, Value>]) -> Vec<Vec<String>> {
  rows
    .iter()
    .map(|row| columns.iter().map(|c| cell_text(row.get(c))).collect())
    .collect()
}

pub fn menu_column_name(delegate: &GridDelegate) -> Option<String> {
  delegate.menu_column_name()
}

fn stamp_rows(rows: &[Map<String, Value>]) -> u64 {
  let mut hash = rows.len() as u64;
  for (ix, row) in rows.iter().enumerate() {
    hash = hash.wrapping_mul(1_099_511_628_211) ^ (ix as u64) ^ (row.len() as u64);
    if let Some((key, value)) = row.iter().next() {
      for byte in key.as_bytes().iter().take(12) {
        hash = hash.wrapping_mul(1_099_511_628_211) ^ u64::from(*byte);
      }
      hash = hash.wrapping_mul(1_099_511_628_211) ^ (cell_text(Some(value)).len() as u64);
    }
    if let Some((key, value)) = row.iter().next_back() {
      for byte in key.as_bytes().iter().take(12) {
        hash = hash.wrapping_mul(1_099_511_628_211) ^ u64::from(*byte);
      }
      hash = hash.wrapping_mul(1_099_511_628_211) ^ (cell_text(Some(value)).len() as u64);
    }
  }
  hash
}

#[cfg(test)]
mod tests {
  use super::GridDelegate;
  use crate::model::GridData;
  use serde_json::{json, Map};

  fn sample_delegate(rows: usize, cols: usize) -> GridDelegate {
    let mut data = GridData::with_defaults(rows.max(1), "select 1".into(), false);
    data.columns = (0..cols)
      .map(|ix| connector::utils::Title {
        name: format!("c{ix}"),
        r#type: "VARCHAR".into(),
      })
      .collect();
    data.rows = (0..rows)
      .map(|row| {
        let mut map = Map::new();
        for col in 0..cols {
          map.insert(format!("c{col}"), json!(format!("r{row}c{col}")));
        }
        map
      })
      .collect();
    GridDelegate::new(data, "duckdb")
  }

  #[test]
  fn display_cache_formats_a_page_once_across_repeated_reads() {
    let grid = sample_delegate(80, 8);
    for _ in 0..40 {
      let rows = grid.cached_rows(4);
      assert_eq!(rows.len(), 80);
      assert_eq!(rows[3][2], "r3c1");
      assert_eq!(grid.cached_columns(4).len(), 9);
    }
    assert_eq!(grid.display_builds.get(), 1);
  }

  #[test]
  fn display_cache_rebuilds_after_the_filter_changes() {
    let mut grid = sample_delegate(6, 2);
    assert_eq!(grid.cached_rows(4).len(), 6);
    grid.data.filter = "r1".into();
    let rows = grid.cached_rows(4);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], "r1c0");
    assert_eq!(grid.display_builds.get(), 2);
  }
}

