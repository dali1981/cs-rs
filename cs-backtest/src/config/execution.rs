use serde::{Deserialize, Serialize};

/// Execution configuration (runtime concern)
///
/// Specifies how to run the backtest: events in parallel (at most one per core, each on a
/// blocking thread) or one after another. Both give the same results in the same order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionConfig {
    pub parallel: bool,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self { parallel: true }
    }
}
