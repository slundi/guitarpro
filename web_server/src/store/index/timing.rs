//! How long the search statements take (Roadmap-web 17.1): each one in the
//! debug log, a warning when one is slow, and each request's total.
//!
//! `RUST_LOG=web_server=info,web_server::store::index::timing=debug`
//! shows them all; the warnings show at the default level. The request's
//! span (`search{q=…}`, at info) says which search a line belongs to.

use std::time::{Duration, Instant};

use tracing::Level;

use super::IndexError;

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

/// Log a whole request's time (`what`: search, suggest…), from `start`,
/// and how it ended: done, cancelled (its request was dropped, see
/// `service::index::cancellable`) or failed.
pub fn log_total<T>(what: &'static str, start: Instant, outcome: &Result<T, IndexError>) {
    let ms = millis(start.elapsed());
    match outcome {
        Ok(_) => tracing::debug!(what, ms, "search request done"),
        Err(err) if is_cancelled(err) => tracing::debug!(what, ms, "search request cancelled"),
        Err(err) => tracing::debug!(what, ms, "search request failed: {err}"),
    }
}

/// Whether `err` is a statement stopped by its connection's progress
/// handler or an interrupt.
pub fn is_cancelled(err: &IndexError) -> bool {
    matches!(
        err,
        IndexError::Sqlite(sqlite) if sqlite.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted)
    )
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
            let found: Result<i32, IndexError> = timed("count", || Ok(42));
            log_total("search", Instant::now(), &found);
            found
        });
        assert_eq!(outcome.ok(), Some(42));
        assert_eq!(steps, ["count"]);
    }

    #[test]
    fn only_an_interrupted_statement_is_cancelled() -> rusqlite::Result<()> {
        let mut conn = rusqlite::Connection::open_in_memory()?;
        conn.progress_handler(1, Some(|| true))?;
        let stopped: Result<i64, IndexError> = conn
            .query_row("SELECT 1", [], |row| row.get(0))
            .map_err(IndexError::from);
        log_total("search", Instant::now(), &stopped);
        assert!(stopped.as_ref().is_err_and(is_cancelled), "{stopped:?}");

        conn.progress_handler(0, None::<fn() -> bool>)?;
        let failed: Result<i64, IndexError> = conn
            .query_row("SELECT * FROM nowhere", [], |row| row.get(0))
            .map_err(IndexError::from);
        log_total("search", Instant::now(), &failed);
        assert!(
            failed.as_ref().is_err_and(|err| !is_cancelled(err)),
            "{failed:?}"
        );
        assert!(!is_cancelled(&IndexError::Io(std::io::Error::other(
            "disk"
        ))));
        Ok(())
    }
}
