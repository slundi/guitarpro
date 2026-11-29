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

/// Send `msg` as one JSON `data:` event; a closed stream (the client left)
/// is ignored, so the work carries on.
pub fn send_event<T: Serialize>(tx: &EventSender, msg: &T) {
    if let Ok(json) = serde_json::to_string(msg) {
        let _ = tx.blocking_send(Ok(Event::default().data(json)));
    }
}
