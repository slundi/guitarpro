//! Server-sent events from a blocking task (the duplicate scan, index runs).

use std::convert::Infallible;

use axum::response::sse::{Event, Sse};
use serde::Serialize;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

pub type EventSender = mpsc::Sender<Result<Event, Infallible>>;
pub type EventStream = Sse<ReceiverStream<Result<Event, Infallible>>>;

/// A channel whose receiving end is the response's event stream.
pub fn channel() -> (EventSender, EventStream) {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    (tx, Sse::new(ReceiverStream::new(rx)))
}

/// Send `msg` as one JSON `data:` event. Returns `false` once the stream is
/// closed (the client left): work that should go on regardless (an index
/// run) ignores it, work done only for the client (a duplicate scan) stops.
pub fn send_event<T: Serialize>(tx: &EventSender, msg: &T) -> bool {
    match serde_json::to_string(msg) {
        Ok(json) => tx.blocking_send(Ok(Event::default().data(json))).is_ok(),
        // Nothing to send, but the client is still there.
        Err(_) => !tx.is_closed(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sending_tells_whether_the_client_is_still_there() {
        let (tx, mut rx) = mpsc::channel::<Result<Event, Infallible>>(4);
        assert!(send_event(&tx, &serde_json::json!({ "type": "progress" })));
        assert!(rx.try_recv().is_ok(), "the event was queued");
        drop(rx);
        assert!(!send_event(&tx, &serde_json::json!({ "type": "progress" })));
    }

    #[test]
    fn the_channel_hands_back_a_stream() {
        let (tx, _stream) = channel();
        assert!(send_event(&tx, &1));
    }
}
