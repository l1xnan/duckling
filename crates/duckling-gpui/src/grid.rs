use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{Map, Value};

use crate::actions::{
  CopyCsv, CopyHtml, CopyJson, CopyMarkdown, CopyText, CopyTsv, CopyWhere, ExportResult,
  FilterByValue, OpenPivot, OpenValueViewer, ProfileColumn, ToggleTranspose,
};

pub const ROW_NUMBER_COL: &str = "#";
use crate::copy::cell_text;
use crate::model::GridData;

fn table_font(cx: &App) -> (SharedString, f32) {
  crate::workspace::current_workspace(cx)
    .map(|ws| {
      let settings = &ws.read(cx).settings;
      (
        settings.table_font_family.clone().into(),
        settings.table_font_size.clamp(8.0, 32.0),
      )
    })
    .unwrap_or_else(|| ("Consolas".into(), 12.0))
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

pub struct GridDelegate {
  pub data: GridData,
  dialect: String,
  anchor: Option<(usize, usize)>,
  focus: Option<(usize, usize)>,
  dragging: bool,
}

impl GridDelegate {
  pub fn new(data: GridData, dialect: impl Into<String>) -> Self {
    Self {
      data,
      dialect: dialect.into(),
      anchor: None,
      focus: None,
      dragging: false,
    }
  }

  pub fn clear_selection(&mut self) {
    self.anchor = None;
    self.focus = None;
    self.dragging = false;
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

  pub fn selected_copy(&self) -> Option<(Vec<String>, Vec<Vec<String>>)> {
    let range = self.selection()?;
    let columns = self.display_columns();
    let rows = self.display_rows();
    let col_ixs: Vec<usize> = (range.c0..=range.c1)
      .filter(|col_ix| {
        columns
          .get(*col_ix)
          .map(|col| col.name.as_ref() != ROW_NUMBER_COL)
          .unwrap_or(false)
      })
      .collect();
    let cols = col_ixs
      .iter()
      .filter_map(|col_ix| columns.get(*col_ix).map(|col| col.name.to_string()))
      .collect::<Vec<_>>();
    if cols.is_empty() {
      return None;
    }
    let matrix = (range.r0..=range.r1)
      .filter_map(|row_ix| {
        rows.get(row_ix).map(|row| {
          col_ixs
            .iter()
            .map(|col_ix| row.get(*col_ix).cloned().unwrap_or_default())
            .collect::<Vec<_>>()
        })
      })
      .collect::<Vec<_>>();
    Some((cols, matrix))
  }

  fn row_number_offset(&self) -> usize {
    self.data.page.saturating_mul(self.data.page_size.max(1))
  }

  fn display_rows(&self) -> Vec<Vec<String>> {
    let cols = self.data.visible_columns();
    let rows = self.data.filtered_rows();
    if self.data.transposed {
      let mut out = Vec::new();
      for col in &cols {
        let mut line = vec![col.name.clone()];
        for row in &rows {
          line.push(cell_text(row.get(&col.name)));
        }
        out.push(line);
      }
      return out;
    }
    let offset = self.row_number_offset();
    rows
      .into_iter()
      .enumerate()
      .map(|(ix, row)| {
        let mut line = vec![(offset + ix + 1).to_string()];
        line.extend(cols.iter().map(|c| cell_text(row.get(&c.name))));
        line
      })
      .collect()
  }

  fn display_columns(&self) -> Vec<Column> {
    if self.data.transposed {
      let rows = self.data.filtered_rows();
      let mut cols = vec![Column::new("field", "Field")
        .width(140.)
        .fixed(gpui_kit::component::table::ColumnFixed::Left)
        .p_0()];
      for (i, _) in rows.iter().enumerate() {
        cols.push(Column::new(format!("r{i}"), format!("{}", i + 1)).width(120.).p_0());
      }
      return cols;
    }
    let rows = self.data.filtered_rows();
    let mut cols = vec![Column::new(ROW_NUMBER_COL, ROW_NUMBER_COL)
      .width(56.)
      .min_width(48.)
      .fixed(gpui_kit::component::table::ColumnFixed::Left)
      .text_right()
      .p_0()];
    cols.extend(self
      .data
      .visible_columns()
      .into_iter()
      .map(|c| {
        let numeric = matches!(
          c.r#type.to_lowercase().as_str(),
          "int" | "integer" | "bigint" | "float" | "double" | "decimal" | "number" | "real"
        ) || c.r#type.to_lowercase().contains("int")
          || c.r#type.to_lowercase().contains("float")
          || c.r#type.to_lowercase().contains("decimal");
        let mut width_chars = c.name.chars().count();
        for row in rows.iter().take(40) {
          width_chars = width_chars.max(cell_text(row.get(&c.name)).chars().count().min(42));
        }
        let width = ((width_chars as f32) * 8.0 + 36.0).clamp(112.0, 360.0);
        let mut col = Column::new(c.name.clone(), c.name.clone())
          .width(width)
          .min_width(96.)
          .sortable()
          .p_0();
        if numeric {
          col = col.text_right();
        }
        col
      })
      .collect::<Vec<_>>());
    if let Some(last) = cols.last_mut() {
      let stretched = last.width.max(px(360.));
      *last = last.clone().width(stretched).p_0();
    }
    cols
  }

  fn data_col_ix(&self, col_ix: usize) -> Option<usize> {
    if self.data.transposed {
      return Some(col_ix);
    }
    col_ix.checked_sub(1)
  }

  pub fn cell_value(&self, row_ix: usize, col_ix: usize) -> Option<(String, Value)> {
    if self.data.transposed {
      return None;
    }
    let data_ix = self.data_col_ix(col_ix)?;
    let cols = self.data.visible_columns();
    let rows = self.data.filtered_rows();
    let col = cols.get(data_ix)?;
    let row = rows.get(row_ix)?;
    Some((
      col.name.clone(),
      row.get(&col.name).cloned().unwrap_or(Value::Null),
    ))
  }
}

impl TableDelegate for GridDelegate {
  fn columns_count(&self, _: &App) -> usize {
    self.display_columns().len()
  }

  fn rows_count(&self, _: &App) -> usize {
    self.display_rows().len()
  }

  fn column(&self, col_ix: usize, _: &App) -> Column {
    self
      .display_columns()
      .get(col_ix)
      .cloned()
      .unwrap_or_else(|| Column::new("x", ""))
  }

  fn render_td(
    &mut self,
    row_ix: usize,
    col_ix: usize,
    _: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    let rows = self.display_rows();
    let text = rows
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
  }

  fn render_th(
    &mut self,
    col_ix: usize,
    _: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    let (family, size) = table_font(cx);
    let pad = table_cell_padding();
    div()
      .w_full()
      .h_full()
      .pl(pad.left)
      .pr(pad.right)
      .flex()
      .items_center()
      .font_family(family)
      .text_size(px(size))
      .child(self.column(col_ix, cx).name)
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
    let cols = self.data.visible_columns();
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
      .menu(rust_i18n::t!("app.transpose").to_string(), Box::new(ToggleTranspose))
      .menu(rust_i18n::t!("app.profile").to_string(), Box::new(ProfileColumn))
      .menu(rust_i18n::t!("app.pivot").to_string(), Box::new(OpenPivot))
      .menu(rust_i18n::t!("app.value_viewer").to_string(), Box::new(OpenValueViewer))
      .menu(rust_i18n::t!("app.export").to_string(), Box::new(ExportResult))
  }
}

pub fn maps_to_matrix(columns: &[String], rows: &[Map<String, Value>]) -> Vec<Vec<String>> {
  rows
    .iter()
    .map(|row| columns.iter().map(|c| cell_text(row.get(c))).collect())
    .collect()
}
