use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::dock::{
  DockAreaRenderer, DockContext, DockPlacement, DockSkin, DragPanel, NodeId, PanelHandle, PanelId,
  PanelState, TabGroupContext, TabGroupRenderer,
};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, IconName, Placement, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::Workspace;

pub(in crate::workspace) struct TabMenuSkin {
  inner: Rc<DockSkin>,
  workspace: WeakEntity<Workspace>,
}

impl TabMenuSkin {
  pub(in crate::workspace) fn new(inner: Rc<DockSkin>, workspace: WeakEntity<Workspace>) -> Rc<Self> {
    Rc::new(Self { inner, workspace })
  }
}

impl DockAreaRenderer for TabMenuSkin {
  fn closed_dock_extent(&self, placement: DockPlacement) -> Pixels {
    self.inner.closed_dock_extent(placement)
  }

  fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    self.inner.frame(window, cx)
  }

  fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    self.inner.center_frame(window, cx)
  }

  fn split_frame(&self, node: NodeId, axis: Axis, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    self.inner.split_frame(node, axis, window, cx)
  }

  fn render_split_handle(
    &self,
    handle: &gpui_kit::base::ResizeHandleContext,
    window: &mut Window,
    cx: &mut App,
  ) -> Option<AnyElement> {
    self.inner.render_split_handle(handle, window, cx)
  }

  fn render_dock(
    &self,
    dock: &DockContext,
    content: AnyElement,
    window: &mut Window,
    cx: &mut App,
  ) -> AnyElement {
    self.inner.render_dock(dock, content, window, cx)
  }

  fn build_placeholder(&self, state: &PanelState, window: &mut Window, cx: &mut App) -> Option<std::sync::Arc<dyn gpui_kit::component::dock::BasePanelView>> {
    self.inner.build_placeholder(state, window, cx)
  }

  fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
    Rc::new(TabMenuGroup {
      inner: self.inner.tab_group_renderer(),
      workspace: self.workspace.clone(),
    })
  }
}

struct TabMenuGroup {
  inner: Rc<dyn TabGroupRenderer>,
  workspace: WeakEntity<Workspace>,
}

impl TabGroupRenderer for TabMenuGroup {
  fn frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    self.inner.frame(group, window, cx)
  }

  fn content_frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    self.inner.content_frame(group, window, cx)
  }

  fn render_tab_bar(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> AnyElement {
    let visible: Vec<usize> = group
      .panels()
      .iter()
      .enumerate()
      .filter(|(_, panel)| panel.visible(cx))
      .map(|(ix, _)| ix)
      .collect();
    if visible.is_empty() || group.is_collapsed() {
      return self.inner.render_tab_bar(group, window, cx);
    }
    render_tabs(group, &visible, self.workspace.clone(), window, cx)
  }

  fn render_active_panel(
    &self,
    panel: AnyView,
    group: &TabGroupContext,
    window: &mut Window,
    cx: &mut App,
  ) -> AnyElement {
    self.inner.render_active_panel(panel, group, window, cx)
  }

  fn render_drop_indicator(
    &self,
    indicator: gpui_kit::component::dock::DropIndicator,
    window: &mut Window,
    cx: &mut App,
  ) -> Option<AnyElement> {
    self.inner.render_drop_indicator(indicator, window, cx)
  }
}

fn render_tabs(
  group: &TabGroupContext,
  visible: &[usize],
  workspace: WeakEntity<Workspace>,
  window: &mut Window,
  cx: &mut App,
) -> AnyElement {
  let active_ix = group.active_ix();
  let displayed = group.active_panel().map(|panel| panel.panel_id(cx));
  let ids: Vec<PanelId> = visible
    .iter()
    .map(|ix| group.panels()[*ix].panel_id(cx))
    .collect();
  let selected = visible.iter().position(|ix| *ix == active_ix).unwrap_or(0);
  let group = group.clone();
  TabBar::new(SharedString::from(format!("workspace-tabs-{}", group.node().as_u64())))
    .w_full()
    .selected_index(selected)
    .children(visible.iter().enumerate().map(|(slot, ix)| {
      let panel_ix = *ix;
      let panel = &group.panels()[panel_ix];
      let panel_id = panel.panel_id(cx);
      let selected = Some(panel_id) == displayed;
      let can_close = group.is_panel_closable(panel_id, cx);
      let title = PanelHandle::of(panel)
        .map(|handle| handle.title(window, cx))
        .unwrap_or_else(|| SharedString::from(panel.panel_name(cx)).into_any_element());
      let click_group = group.clone();
      let close_group = group.clone();
      let mut tab = Tab::new()
        .selected(selected)
        .child(title)
        .on_click(move |_, window, cx| click_group.select_tab(panel_ix, window, cx))
        .when(can_close, |this| {
          this
            .suffix(
              Button::new(("close-workspace-tab", slot))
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
                .on_click({
                  let close_group = close_group.clone();
                  move |_, window, cx| {
                    cx.stop_propagation();
                    close_group.close(panel_id, window, cx);
                  }
                }),
            )
            .on_aux_click({
              let close_group = close_group.clone();
              move |event: &ClickEvent, window, cx| {
                if event.is_middle_click() {
                  cx.stop_propagation();
                  close_group.close(panel_id, window, cx);
                }
              }
            })
        });
      if group.is_draggable() {
        if let Some(drag) = group.drag_panel(panel_ix, cx) {
          let label = workspace
            .upgrade()
            .map(|ws| ws.read(cx).tab_menu_label(panel_id, cx))
            .unwrap_or_default();
          tab = tab.on_drag(drag, move |_, _, _, cx| {
            cx.new(|_| TabDragPreview { label: label.clone() })
          });
        }
      }
      if group.is_droppable() {
        let drop_group = group.clone();
        tab = tab
          .drag_over::<DragPanel>(|this, _, _, cx| this.border_color(cx.theme().drag_border))
          .on_drop(move |drag: &DragPanel, window, cx| {
            drop_group.drop_panel(drag.clone(), Some(panel_ix), true, window, cx);
          });
      }
      tab
    }))
    .context_menu({
      let ids = ids.clone();
      let workspace = workspace.clone();
      move |ix, menu, _, cx| {
        let Some(panel_id) = ids.get(ix).copied() else {
          return menu;
        };
        tab_context_menu(menu, panel_id, workspace.clone(), cx)
      }
    })
    .into_any_element()
}

struct TabDragPreview {
  label: String,
}

impl Render for TabDragPreview {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    div()
      .px_3()
      .py_1()
      .border_1()
      .border_color(cx.theme().border)
      .rounded(cx.theme().radius)
      .bg(cx.theme().tokens.tab_active)
      .child(self.label.clone())
  }
}

pub(in crate::workspace) fn tab_context_menu(
  menu: PopupMenu,
  panel_id: PanelId,
  workspace: WeakEntity<Workspace>,
  cx: &App,
) -> PopupMenu {
  let Some(view) = workspace.upgrade() else {
    return menu;
  };
  let label = view.read(cx).tab_menu_label(panel_id, cx);
  let can_reveal = view.read(cx).tab_can_reveal(panel_id, cx);
  let favorite = view.read(cx).tab_is_favorite(panel_id, cx);
  let can_favorite = view.read(cx).tab_can_reveal(panel_id, cx);
  let close_view = workspace.clone();
  let others_view = workspace.clone();
  let right_view = workspace.clone();
  let split_right_view = workspace.clone();
  let split_down_view = workspace.clone();
  let favorite_view = workspace.clone();
  let reveal_view = workspace.clone();
  let mut menu = menu
    .item(PopupMenuItem::new(rust_i18n::t!("app.close").to_string()).on_click(move |_, window, cx| {
      _ = close_view.update(cx, |this, cx| this.close_tab(panel_id, window, cx));
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.close_other").to_string()).on_click(move |_, window, cx| {
      _ = others_view.update(cx, |this, cx| this.close_other_tabs(panel_id, window, cx));
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.close_right").to_string()).on_click(move |_, window, cx| {
      _ = right_view.update(cx, |this, cx| this.close_tabs_to_right(panel_id, window, cx));
    }))
    .separator()
    .item(PopupMenuItem::new(rust_i18n::t!("app.split_right").to_string()).on_click(move |_, window, cx| {
      _ = split_right_view.update(cx, |this, cx| this.split_tab(panel_id, Placement::Right, window, cx));
    }))
    .item(PopupMenuItem::new(rust_i18n::t!("app.split_down").to_string()).on_click(move |_, window, cx| {
      _ = split_down_view.update(cx, |this, cx| this.split_tab(panel_id, Placement::Bottom, window, cx));
    }))
    .separator();
  if can_favorite {
    menu = menu.item(
      PopupMenuItem::new(if favorite {
        rust_i18n::t!("app.unpin").to_string()
      } else {
        rust_i18n::t!("app.favorite").to_string()
      })
      .on_click(move |_, _, cx| {
        _ = favorite_view.update(cx, |this, cx| this.toggle_tab_favorite(panel_id, cx));
      }),
    );
  }
  if can_reveal {
    menu = menu.item(PopupMenuItem::new(rust_i18n::t!("app.reveal_in_sidebar").to_string()).on_click(
      move |_, window, cx| {
        _ = reveal_view.update(cx, |this, cx| this.reveal_tab(panel_id, window, cx));
      },
    ));
  }
  menu.separator().item(PopupMenuItem::new(rust_i18n::t!("app.copy").to_string()).on_click(move |_, _, cx| {
    cx.write_to_clipboard(ClipboardItem::new_string(label.clone()));
  }))
}
