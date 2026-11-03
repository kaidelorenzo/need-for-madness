//! Opt-in tracing work counts, kept outside deterministic/rollback state.
pub(super) const TARGET: &str = "nfm_sim::ai::search";

pub(super) struct WorkSpan {
    span: tracing::span::EnteredSpan,
    steps: u32,
}
impl WorkSpan {
    pub fn new(span: tracing::Span) -> Self {
        Self {
            span: span.entered(),
            steps: 0,
        }
    }
    pub fn step(&mut self) {
        self.steps += 1;
    }
}
impl Drop for WorkSpan {
    fn drop(&mut self) {
        self.span.record("steps", self.steps);
    }
}
