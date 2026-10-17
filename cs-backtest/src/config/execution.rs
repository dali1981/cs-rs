use serde::{Deserialize, Serialize};

/// Execution configuration (runtime concern)
///
/// Specifies how to run the backtest: concurrently (async tasks interleaved on one thread,
/// via `join_all`, not on several threads) or sequentially.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionConfig {
    pub parallel: bool,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self { parallel: true }
    }
}
