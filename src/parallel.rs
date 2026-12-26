// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! Bounded worker threads whose results never depend on how many there are.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

static THREADS: AtomicUsize = AtomicUsize::new(0);

pub fn set_threads(count: usize) {
    THREADS.store(count, Ordering::Relaxed);
}

/// The configured thread count, else the CPUs the cgroup quota allows.
pub fn threads() -> usize {
    match THREADS.load(Ordering::Relaxed) {
        0 => thread::available_parallelism().map_or(4, |count| count.get()),
        count => count,
    }
}

/// `items.iter().map(work).collect()` with at most `limit` items in work at a time.
pub fn run<T: Sync, R: Send>(
    items: &[T],
    limit: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                return done;
            };
            done.push((index, work(item)));
        }
    };
    let mut done: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..limit.clamp(1, items.len().max(1)))
            .map(|_| scope.spawn(worker))
            .collect();
        let joined = workers.into_iter().map(|worker| worker.join().expect("worker"));
        joined.flatten().collect()
    });
    done.sort_unstable_by_key(|&(index, _)| index);
    done.into_iter().map(|(_, result)| result).collect()
}

/// `run` on every thread, for many small items.
pub fn map<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let size = items.len().div_ceil(threads() * 8).max(1);
    let chunks: Vec<&[T]> = items.chunks(size).collect();
    let mapped =
        run(&chunks, threads(), |chunk| chunk.iter().map(&work).collect::<Vec<R>>());
    mapped.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_keeps_item_order_for_any_thread_count() {
        let items: Vec<u32> = (0..10_000).collect();
        let expected: Vec<u32> = items.iter().map(|item| item * 3).collect();
        for count in [1, 3, 16] {
            set_threads(count);
            assert_eq!(map(&items, |item| item * 3), expected);
        }
        set_threads(0);
        assert!(map(&[] as &[u32], |item| *item).is_empty());
    }

    #[test]
    fn run_bounds_the_items_in_work() {
        let items: Vec<usize> = (0..100).collect();
        let (busy, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let doubled = run(&items, 3, |item| {
            most.fetch_max(busy.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            thread::yield_now();
            busy.fetch_sub(1, Ordering::SeqCst);
            item * 2
        });
        assert_eq!(doubled, items.iter().map(|item| item * 2).collect::<Vec<_>>());
        assert!(most.load(Ordering::SeqCst) <= 3);
    }
}
