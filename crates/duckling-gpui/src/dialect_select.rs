use gpui_kit::component::searchable_list::{
  SearchableListDelegate, SearchableListItem, SearchableVec,
};
use gpui_kit::component::{h_flex, Icon, IconName, IndexPath, Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Task, Window};

use crate::dialect_icons::{connection_icon, DIALECTS};

#[derive(Debug, Clone, Copy)]
pub struct DialectOption(pub &'static str);

impl SearchableListItem for DialectOption {
  type Value = &'static str;

  fn title(&self) -> SharedString {
    SharedString::from(self.0)
  }

  fn value(&self) -> &Self::Value {
    &self.0
  }
}

#[derive(Clone)]
pub struct DialectSelectDelegate(SearchableVec<DialectOption>);

impl DialectSelectDelegate {
  pub fn new() -> Self {
    Self(SearchableVec::new(
      DIALECTS.iter().copied().map(DialectOption).collect::<Vec<_>>(),
    ))
  }
}

impl SearchableListDelegate for DialectSelectDelegate {
  type Item = DialectOption;

  fn items_count(&self, section: usize) -> usize {
    self.0.items_count(section)
  }

  fn item(&self, ix: IndexPath) -> Option<&Self::Item> {
    self.0.item(ix)
  }

  fn position<V>(&self, value: &V) -> Option<IndexPath>
  where
    Self::Item: SearchableListItem<Value = V>,
    V: PartialEq,
  {
    self.0.position(value)
  }

  fn perform_search(&mut self, query: &str, window: &mut Window, cx: &mut App) -> Task<()> {
    self.0.perform_search(query, window, cx)
  }

  fn render_item(
    &self,
    _ix: IndexPath,
    item: &Self::Item,
    checked: bool,
    _: &mut Window,
    _: &mut App,
  ) -> Option<AnyElement> {
    Some(
      h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .child(connection_icon(item.0))
        .child(
          h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(item.title()),
        )
        .when(checked, |row| row.child(Icon::new(IconName::Check).with_size(Size::Small)))
        .into_any_element(),
    )
  }
}