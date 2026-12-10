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
    outcome
}

/// Log a whole request's time (`what`: search, suggest…), from `start`.
pub fn log_total(what: &'static str, start: Instant) {
    tracing::debug!(what, ms = millis(start.elapsed()), "search request done");
}

/// What the tests read of the log: the steps timed while running `run` on
/// this thread, in order.
#[cfg(test)]
pub fn steps_of<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    use std::sync::{Arc, Mutex};

    use tracing::field::{Field, Visit};
    use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

    struct StepName(Option<String>);

    impl Visit for StepName {
        fn record_str(&mut self, field: &Field, value: &str) {
            if field.name() == "step" {
                self.0 = Some(value.to_owned());
            }
        }

        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "step" {
                self.0 = Some(format!("{value:?}"));
            }
        }
    }

    struct Steps(Arc<Mutex<Vec<String>>>);

    impl<S: tracing::Subscriber> Layer<S> for Steps {
        fn on_event(&self, event: &tracing::Event<'_>, _context: Context<'_, S>) {
            let mut name = StepName(None);
            event.record(&mut name);
            if let (Some(name), Ok(mut steps)) = (name.0, self.0.lock()) {
                steps.push(name);
            }
        }
    }

    let steps = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(Steps(Arc::clone(&steps)));
    let outcome = tracing::subscriber::with_default(subscriber, run);
    let steps = steps.lock().map(|steps| steps.clone()).unwrap_or_default();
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
