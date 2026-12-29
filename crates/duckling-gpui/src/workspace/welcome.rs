
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dock::{
  BasePanel,
  Panel, PanelEvent,
};
use gpui_kit::component::empty::{
  Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::{
  h_flex, v_flex, ActiveTheme as _, IconName,
};
use gpui_kit::*;

use super::helpers::with_workspace_window;

pub(super) struct WelcomePanel {
  pub(super) focus: FocusHandle,
}

impl EventEmitter<PanelEvent> for WelcomePanel {}
impl Focusable for WelcomePanel {
  fn focus_handle(&self, _: &App) -> FocusHandle {
    self.focus.clone()
  }
}
impl BasePanel for WelcomePanel {
  fn panel_name(&self) -> &'static str {
    "WelcomePanel"
  }
}
impl Panel for WelcomePanel {
  fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    rust_i18n::t!("app.welcome").to_string()
  }
}
impl Render for WelcomePanel {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    v_flex()
      .size_full()
      .items_center()
      .justify_center()
      .bg(cx.theme().background)
      .child(
        Empty::new()
          .header(
            EmptyHeader::new()
              .media(
                EmptyMedia::new()
                  .with_variant(EmptyMediaVariant::Icon)
                  .child(crate::dialect_icons::panel_database_icon()),
              )
              .title(EmptyTitle::new().child(rust_i18n::t!("app.welcome_title").to_string()))
              .description(
                EmptyDescription::new().child(rust_i18n::t!("app.welcome_hint").to_string()),
              ),
          )
          .content(
            EmptyContent::new().child(
              h_flex()
                .gap_2()
                .child(
                  Button::new("welcome-add")
                    .primary()
                    .label(rust_i18n::t!("app.add_connection").to_string())
                    .on_click(|_, window, cx| {
                      with_workspace_window(window, cx, |this, window, cx| {
                        this.open_connection_dialog(window, cx);
                      });
                    }),
                )
                .child(
                  Button::new("welcome-sql")
                    .outline()
                    .label(rust_i18n::t!("app.new_sql").to_string())
                    .on_click(|_, window, cx| {
                      with_workspace_window(window, cx, |this, window, cx| {
                        this.open_sql("SELECT 1;".into(), window, cx);
                      });
                    }),
                ),
            ),
          ),
      )
  }
}
