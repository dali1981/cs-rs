//! Bounded concurrent or sequential fallible batch execution.

use std::future::Future;

use futures::stream::{self, StreamExt, TryStreamExt};
use tokio::runtime::Handle;

/// Runs a batch of async work items and returns their results in input order.
pub struct BatchRunner;

impl BatchRunner {
    fn concurrency() -> usize {
        std::thread::available_parallelism().map_or(4, |n| n.get())
    }

    /// Run `f` over `items`, returning the first error. With `parallel`, at most one
    /// item per core is in flight; inside a Tokio runtime each runs on a blocking
    /// thread, because the adapter reads and the pricing are synchronous.
    pub async fn try_run<T, F, Fut, R, E>(items: Vec<T>, parallel: bool, f: F) -> Result<Vec<R>, E>
    where
        T: Send + 'static,
        F: Fn(T) -> Fut,
        Fut: Future<Output = Result<R, E>> + Send + 'static,
        R: Send + 'static,
        E: Send + 'static,
    {
        if !parallel {
            let mut results = Vec::with_capacity(items.len());
            for item in items {
                results.push(f(item).await?);
            }
            return Ok(results);
        }

        let runtime = Handle::try_current().ok();
        let tasks = items.into_iter().enumerate().map(|(index, item)| {
            let work = f(item);
            let runtime = runtime.clone();
            async move {
                let result = match runtime {
                    Some(handle) => tokio::task::spawn_blocking({
                        let handle = handle.clone();
                        move || handle.block_on(work)
                    })
                    .await
                    // Nothing aborts these tasks, so a join error is a panic in `work`.
                    .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic())),
                    None => work.await,
                };
                result.map(|value| (index, value))
            }
        });
        let mut indexed: Vec<(usize, R)> = stream::iter(tasks)
            .buffer_unordered(Self::concurrency())
            .try_collect()
            .await?;
        indexed.sort_by_key(|(index, _)| *index);
        Ok(indexed.into_iter().map(|(_, value)| value).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parallel_overlaps_blocking_work_and_keeps_input_order() {
        if BatchRunner::concurrency() < 2 {
            return;
        }
        let (running, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        // The first item finishes last.
        let out: Result<Vec<u64>, ()> = BatchRunner::try_run(vec![200, 20], true, |millis| {
            let (running, peak) = (Arc::clone(&running), Arc::clone(&peak));
            async move {
                peak.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(millis));
                running.fetch_sub(1, Ordering::SeqCst);
                Ok(millis)
            }
        })
        .await;
        assert_eq!(out, Ok(vec![200, 20]));
        assert_eq!(peak.load(Ordering::SeqCst), 2, "work never overlapped");
    }

    #[test]
    fn both_modes_agree_and_propagate_errors_outside_tokio() {
        for parallel in [false, true] {
            let run = |items: Vec<i32>| {
                futures::executor::block_on(BatchRunner::try_run(items, parallel, |i| async move {
                    if i < 0 {
                        Err(i)
                    } else {
                        Ok(i * 2)
                    }
                }))
            };
            assert_eq!(run(vec![3, 1, 2]), Ok(vec![6, 2, 4]));
            assert_eq!(run(vec![1, -1, 2]), Err(-1));
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[should_panic(expected = "worker boom")]
    async fn a_worker_panic_reaches_the_caller() {
        let _: Result<Vec<()>, ()> =
            BatchRunner::try_run(vec![()], true, |()| async { panic!("worker boom") }).await;
    }
}
