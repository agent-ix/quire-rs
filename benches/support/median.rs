//! Median wall time, for the limits the benches assert.

use std::time::{Duration, Instant};

/// Median time of one call of `run` over `samples` calls. Dropping the result
/// is not timed.
pub fn median<T>(samples: usize, mut run: impl FnMut() -> T) -> Duration {
    let mut times: Vec<Duration> = (0..samples)
        .map(|_| {
            let start = Instant::now();
            let result = run();
            let elapsed = start.elapsed();
            drop(result);
            elapsed
        })
        .collect();
    times.sort_unstable();
    times[samples / 2]
}
