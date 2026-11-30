//! Server-sent events from a service's event channel (the duplicate scan,
//! index runs): one JSON `data:` event per message.

use std::convert::Infallible;

use axum::response::sse::{Event, Sse};
use serde::Serialize;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt};

/// The response streaming `events`. When the client goes away the stream,
/// and with it the receiver, is dropped: the service sees its sends fail.
pub fn stream<T: Serialize + Send + 'static>(
    events: mpsc::Receiver<T>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(ReceiverStream::new(events).map(|event| Ok(json_event(&event))))
}

fn json_event<T: Serialize>(event: &T) -> Event {
    Event::default()
        .json_data(event)
        .unwrap_or_else(|err| Event::default().comment(format!("unserializable event: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[tokio::test]
    async fn each_message_is_a_json_data_event() {
        let (tx, rx) = mpsc::channel(4);
        let sent = tx
            .send(serde_json::json!({ "type": "progress", "current": 1 }))
            .await;
        assert!(sent.is_ok());
        drop(tx);
        let response = stream(rx).into_response();
        let body = axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap_or_default();
        assert_eq!(
            String::from_utf8_lossy(&body),
            "data: {\"current\":1,\"type\":\"progress\"}\n\n"
        );
    }

    #[tokio::test]
    async fn dropping_the_stream_closes_the_channel() {
        let (tx, rx) = mpsc::channel::<u8>(4);
        drop(stream(rx));
        assert!(tx.is_closed());
    }
}
