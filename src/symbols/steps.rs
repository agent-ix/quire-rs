//! Counts the work of the loops that run once per declaration, so a test can
//! state how it grows without a clock (FR-051-AC-112).
//!
//! Every loop that looks for something near a declaration calls [`count`]. In a
//! build without tests it does nothing.

#[cfg(test)]
thread_local! {
    static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Record `steps` steps of a loop.
#[inline(always)]
pub(crate) fn count(steps: usize) {
    #[cfg(test)]
    STEPS.with(|total| total.set(total.get() + steps));
    #[cfg(not(test))]
    let _ = steps;
}

/// The steps that `run` takes on this thread.
#[cfg(test)]
#[cfg_attr(not(feature = "rust-symbols"), allow(dead_code))]
pub(crate) fn taken(run: impl FnOnce()) -> usize {
    let before = STEPS.with(std::cell::Cell::get);
    run();
    STEPS.with(std::cell::Cell::get) - before
}
