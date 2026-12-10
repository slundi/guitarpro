//! How long the search statements take (Roadmap-web 17.1): each one in the
//! debug log, a warning when one is slow, and each request's total.
//!
//! `RUST_LOG=web_server=info,web_server::store::index::timing=debug`
//! shows them all; the warnings show at the default level. The request's
//! span (`search{q=…}`, at info) says which search a line belongs to.

use std::time::{Duration, Instant};

use tracing::Level;

/// A statement taking this long or longer is logged as a warning.
pub const SLOW_STATEMENT: Duration = Duration::from_millis(100);

/// The level a statement that took `elapsed` is logged at.
pub fn level_of(elapsed: Duration) -> Level {
    if elapsed >= SLOW_STATEMENT {
        Level::WARN
    } else {
        Level::DEBUG
    }
}

fn millis(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.0
}

/// Run the statement `step` (its prepare and every row read) and log how
/// long it took.
pub fn timed<T>(step: &'static str, run: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let outcome = run();
    let elapsed = start.elapsed();
    let ms = millis(elapsed);
    if level_of(elapsed) == Level::WARN {
        tracing::warn!(step, ms, "slow search statement");
    } else {
        tracing::debug!(step, ms, "search statement");
    }
    #[cfg(test)]
    TIMED.with_borrow_mut(|steps| {
        if let Some(steps) = steps {
            steps.push(step);
        }
    });
    outcome
}

/// Log a whole request's time (`what`: search, suggest…), from `start`.
pub fn log_total(what: &'static str, start: Instant) {
    tracing::debug!(what, ms = millis(start.elapsed()), "search request done");
}

#[cfg(test)]
thread_local! {
    /// The steps [`timed`] while [`steps_of`] listens on this thread (not
    /// through the log: tracing's callsite cache is shared by the test
    /// threads, so a test subscriber can miss events).
    static TIMED: std::cell::RefCell<Option<Vec<&'static str>>> =
        const { std::cell::RefCell::new(None) };
}

/// The steps timed while running `run` on this thread, in order.
#[cfg(test)]
pub fn steps_of<T>(run: impl FnOnce() -> T) -> (T, Vec<&'static str>) {
    TIMED.set(Some(Vec::new()));
    let outcome = run();
    let steps = TIMED.take().unwrap_or_default();
    (outcome, steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_from_100_ms_is_a_warning() {
        assert_eq!(level_of(Duration::from_millis(3)), Level::DEBUG);
        assert_eq!(level_of(Duration::from_millis(99)), Level::DEBUG);
        assert_eq!(level_of(SLOW_STATEMENT), Level::WARN);
        assert_eq!(level_of(Duration::from_secs(8)), Level::WARN);
    }

    #[test]
    fn a_timed_statement_gives_its_outcome_and_logs_its_step() {
        let (outcome, steps) = steps_of(|| {
            let found = timed("count", || 42);
            log_total("search", Instant::now());
            found
        });
        assert_eq!(outcome, 42);
        assert_eq!(steps, ["count"]);
    }
}
