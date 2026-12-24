use std::future::Future;
use std::sync::Arc;

use duckling_core::Engine;

#[derive(Clone)]
pub struct Runtime {
  tokio: Arc<tokio::runtime::Runtime>,
  pub engine: Arc<Engine>,
}

impl Runtime {
  pub fn new(engine: Engine) -> Self {
    let tokio = tokio::runtime::Builder::new_multi_thread()
      .enable_all()
      .build()
      .expect("tokio runtime");
    Self {
      tokio: Arc::new(tokio),
      engine: Arc::new(engine),
    }
  }

  pub fn block_on<F: Future>(&self, fut: F) -> F::Output {
    self.tokio.block_on(fut)
  }
}
