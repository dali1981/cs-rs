//! Concurrent or sequential async batch execution.

use std::future::Future;

/// Runs a slice of async work items either concurrently (single-threaded cooperative join)
/// or sequentially.
pub struct BatchRunner;

impl BatchRunner {
    pub async fn run<'a, T: 'a, F, Fut, R>(items: &'a [T], parallel: bool, f: F) -> Vec<R>
    where
        F: Fn(&'a T) -> Fut,
        Fut: Future<Output = R> + Send,
        R: Send,
    {
        if parallel {
            let futures: Vec<_> = items.iter().map(&f).collect();
            futures::future::join_all(futures).await
        } else {
            let mut results = Vec::with_capacity(items.len());
            for item in items {
                results.push(f(item).await);
            }
            results
        }
    }
}
