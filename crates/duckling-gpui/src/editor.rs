use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::CompletionProvider;
use gpui_kit::component::Rope;
use gpui_kit::*;
use lsp_types::{CompletionContext, CompletionItem, CompletionResponse};

use crate::model::SchemaCache;
use crate::sql::completion_candidates;

#[derive(Clone)]
pub struct SqlCompletion {
  pub schema: Arc<Mutex<SchemaCache>>,
}

impl CompletionProvider for SqlCompletion {
  fn completions(
    &self,
    text: &Rope,
    offset: usize,
    _: CompletionContext,
    _: &mut Window,
    cx: &mut App,
  ) -> Task<anyhow::Result<CompletionResponse>> {
    let sql = text.to_string();
    let schema = self.schema.clone();
    cx.background_spawn(async move {
      let cache = schema.lock().map(|g| g.clone()).unwrap_or_default();
      let items = completion_candidates(&sql, offset, &cache.tables, &cache.functions)
        .into_iter()
        .map(|label| CompletionItem {
          label,
          ..Default::default()
        })
        .collect::<Vec<_>>();
      Ok(CompletionResponse::Array(items))
    })
  }

  fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
    new_text.chars().any(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
  }
}

pub fn attach_completion(state: &mut gpui_kit::component::input::EditorState, schema: Arc<Mutex<SchemaCache>>) {
  state.lsp_mut().completion_provider = Some(Rc::new(SqlCompletion { schema }));
}
