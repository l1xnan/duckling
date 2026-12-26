#[derive(Debug, Default, Clone)]
pub struct QueryRequestTracker {
  seq: u64,
  active_id: Option<String>,
}

impl QueryRequestTracker {
  pub fn begin(&mut self) -> (u64, String, Option<String>) {
    let superseded = self.active_id.take();
    self.seq = self.seq.wrapping_add(1);
    let id = format!("gpui-{}", self.seq);
    self.active_id = Some(id.clone());
    (self.seq, id, superseded)
  }

  pub fn cancel(&mut self) -> Option<String> {
    self.seq = self.seq.wrapping_add(1);
    self.active_id.take()
  }

  pub fn finish(&mut self, id: &str) {
    if self.active_id.as_deref() == Some(id) {
      self.active_id = None;
    }
  }

  pub fn is_current(&self, seq: u64) -> bool {
    self.seq == seq
  }

  pub fn active_id(&self) -> Option<&str> {
    self.active_id.as_deref()
  }
}

pub fn should_retry_unregistered(err: &str, retries: u8, max_retries: u8, request_current: bool) -> bool {
  request_current && retries < max_retries && err.to_lowercase().contains("not registered")
}

pub fn cancel_ids(ids: impl IntoIterator<Item = String>) -> Vec<String> {
  let mut out = Vec::new();
  for id in ids {
    if !id.trim().is_empty() && !out.iter().any(|existing| existing == &id) {
      out.push(id);
    }
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn begin_returns_superseded_request_id() {
    let mut tracker = QueryRequestTracker::default();
    let (seq1, id1, superseded) = tracker.begin();
    assert!(superseded.is_none());
    assert!(tracker.is_current(seq1));
    let (seq2, id2, superseded) = tracker.begin();
    assert_eq!(superseded.as_deref(), Some(id1.as_str()));
    assert_ne!(id1, id2);
    assert!(!tracker.is_current(seq1));
    assert!(tracker.is_current(seq2));
    tracker.finish(&id2);
    assert!(tracker.active_id().is_none());
  }

  #[test]
  fn cancel_invalidates_current_and_returns_active_id() {
    let mut tracker = QueryRequestTracker::default();
    let (seq, id, _) = tracker.begin();
    assert_eq!(tracker.cancel().as_deref(), Some(id.as_str()));
    assert!(!tracker.is_current(seq));
    assert!(tracker.active_id().is_none());
    assert!(tracker.cancel().is_none());
  }

  #[test]
  fn retry_after_cancel_does_not_restart_request() {
    let mut tracker = QueryRequestTracker::default();
    let (seq, id, _) = tracker.begin();
    tracker.finish(&id);
    assert!(should_retry_unregistered(
      "connection is not registered",
      0,
      20,
      tracker.is_current(seq)
    ));
    tracker.cancel();
    assert!(!tracker.is_current(seq));
    assert!(!should_retry_unregistered(
      "connection is not registered",
      1,
      20,
      tracker.is_current(seq)
    ));
  }

  #[test]
  fn cancel_ids_keeps_unique_non_empty_ids() {
    assert_eq!(
      cancel_ids(["gpui-1".into(), "".into(), "gpui-1".into(), "gpui-2".into()]),
      vec!["gpui-1".to_string(), "gpui-2".to_string()]
    );
  }
}
