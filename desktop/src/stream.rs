//! Streamed responses over Tauri IPC.
//!
//! The custom protocol hands each response back in one piece, so the SSE
//! progress of index runs (`POST /api/index/rebuild`) and duplicate scans
//! (`POST /api/duplicates`) would only show once the job ends. The page
//! sends those two requests through the [`stream_request`] command instead:
//! the same router answers, and each chunk of the body goes to the page as
//! it comes, through a [`Channel`]. [`cancel_stream`] drops the body, which
//! stops the job as a browser going away does.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use http_body_util::BodyExt;
use serde::Serialize;
use tauri::ipc::Channel;
use tokio::sync::oneshot;
use tower::ServiceExt;

/// What the page receives on the channel, in order: the body's chunks, then
/// one `end`. A non-2xx answer (e.g. `409` while another run is going) is
/// only an `end` carrying the error body.
#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamEvent {
    /// A piece of the body (whole SSE messages).
    Chunk { text: String },
    /// The response is over: its status and, for a failure, its body.
    End { status: u16, body: String },
}

/// The router and the streams the page may still cancel.
pub struct Streams {
    router: Router,
    cancels: Mutex<HashMap<String, oneshot::Sender<()>>>,
}

impl Streams {
    pub fn new(router: Router) -> Arc<Self> {
        Arc::new(Self {
            router,
            cancels: Mutex::new(HashMap::new()),
        })
    }

    /// Register stream `id`: the receiver resolves when it is cancelled.
    fn register(&self, id: &str) -> oneshot::Receiver<()> {
        let (sender, receiver) = oneshot::channel();
        self.lock().insert(id.to_owned(), sender);
        receiver
    }

    /// Forget stream `id`, cancelling it if it is still going. Whether it
    /// was.
    fn remove(&self, id: &str) -> bool {
        self.lock().remove(id).is_some()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, oneshot::Sender<()>>> {
        // The map holds no invariant a panicking holder could break.
        self.cancels.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `POST <path>` with the JSON `body` as stream `id`, handing the
    /// response to `send` (see [`forward`]) until it ends or is cancelled.
    async fn run(
        &self,
        id: &str,
        path: &str,
        body: String,
        send: impl FnMut(StreamEvent) -> bool,
    ) -> Result<(), String> {
        let request = json_post(path, body)?;
        let cancelled = self.register(id);
        forward(self.router.clone(), request, cancelled, send).await;
        self.remove(id);
        Ok(())
    }

    /// Stop stream `id`. Whether it was still going.
    fn cancel(&self, id: &str) -> bool {
        let cancelled = self.remove(id);
        if cancelled {
            tracing::debug!(id, "stream cancelled by the page");
        }
        cancelled
    }
}

/// `POST <path>` with the JSON `body`, streaming the response to
/// `on_event`. `id` names the stream for [`cancel_stream`].
#[tauri::command]
pub async fn stream_request(
    streams: tauri::State<'_, Arc<Streams>>,
    id: String,
    path: String,
    body: String,
    on_event: Channel<StreamEvent>,
) -> Result<(), String> {
    streams
        .run(&id, &path, body, |event| on_event.send(event).is_ok())
        .await
}

/// Stop stream `id` (the page aborted it). Nothing happens if it already
/// ended.
#[tauri::command]
pub fn cancel_stream(streams: tauri::State<'_, Arc<Streams>>, id: String) {
    streams.cancel(&id);
}

/// A `POST` of `body` as JSON to `path`, which must be a path of the app
/// (`/api/...`), not a URL.
fn json_post(path: &str, body: String) -> Result<Request<Body>, String> {
    if !path.starts_with('/') || path.starts_with("//") {
        return Err(format!("not a path of the app: {path}"));
    }
    Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .map_err(|err| err.to_string())
}

/// Answer `request` with `router` and hand the response to `send`: each
/// chunk of a successful body as it comes, then an `end`. Stops early, and
/// drops the body, when `cancelled` resolves (a cancel, or its sender
/// dropped) or `send` returns `false` (the page is gone).
async fn forward(
    router: Router,
    request: Request<Body>,
    mut cancelled: oneshot::Receiver<()>,
    mut send: impl FnMut(StreamEvent) -> bool,
) {
    let response = match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let success = response.status().is_success();
    let status = response.status().as_u16();
    let mut body = response.into_body();

    if !success {
        let text = match body.collect().await {
            Ok(collected) => String::from_utf8_lossy(&collected.to_bytes()).into_owned(),
            Err(err) => err.to_string(),
        };
        send(StreamEvent::End { status, body: text });
        return;
    }

    loop {
        tokio::select! {
            _ = &mut cancelled => return,
            frame = body.frame() => match frame {
                None => break,
                Some(Err(err)) => {
                    tracing::warn!("streamed response failed: {err}");
                    send(StreamEvent::End { status: 500, body: err.to_string() });
                    return;
                }
                Some(Ok(frame)) => {
                    let Ok(data) = frame.into_data() else { continue };
                    let text = String::from_utf8_lossy(&data).into_owned();
                    if !send(StreamEvent::Chunk { text }) {
                        return;
                    }
                }
            },
        }
    }
    send(StreamEvent::End {
        status,
        body: String::new(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::sse::{Event, Sse};
    use axum::routing::post;
    use std::convert::Infallible;
    use std::time::Duration;
    use tokio::sync::mpsc;
    use tokio_stream::StreamExt;
    use tokio_stream::wrappers::ReceiverStream;

    /// `/events` streams what the test sends on the returned sender, as SSE
    /// (like the index and duplicate handlers); `/busy` answers 409.
    fn router() -> (Router, mpsc::Sender<String>) {
        let (sender, receiver) = mpsc::channel::<String>(8);
        let receiver = Arc::new(Mutex::new(Some(receiver)));
        let router = Router::new()
            .route(
                "/events",
                post(move || {
                    // A second request gets an empty stream.
                    let receiver = receiver
                        .lock()
                        .ok()
                        .and_then(|mut slot| slot.take())
                        .unwrap_or_else(|| mpsc::channel(1).1);
                    async move {
                        Sse::new(
                            ReceiverStream::new(receiver)
                                .map(|text| Ok::<_, Infallible>(Event::default().data(text))),
                        )
                    }
                }),
            )
            .route(
                "/busy",
                post(|| async { (StatusCode::CONFLICT, "{\"error\":\"busy\"}") }),
            );
        (router, sender)
    }

    fn request(path: &str) -> Request<Body> {
        json_post(path, "{}".into()).unwrap_or_default()
    }

    #[test]
    fn only_paths_of_the_app_are_accepted() {
        assert!(json_post("/api/index/rebuild", "{}".into()).is_ok());
        for path in ["http://example.org/", "//example.org/x", "api/x", ""] {
            assert!(json_post(path, "{}".into()).is_err(), "{path}");
        }
    }

    #[test]
    fn events_serialize_with_a_kind_tag() -> Result<(), serde_json::Error> {
        let chunk = StreamEvent::Chunk {
            text: "data: 1\n\n".into(),
        };
        assert_eq!(
            serde_json::to_string(&chunk)?,
            r#"{"kind":"chunk","text":"data: 1\n\n"}"#
        );
        let end = StreamEvent::End {
            status: 409,
            body: "x".into(),
        };
        assert_eq!(
            serde_json::to_string(&end)?,
            r#"{"kind":"end","status":409,"body":"x"}"#
        );
        Ok(())
    }

    #[tokio::test]
    async fn each_message_is_sent_as_it_comes_then_the_end() {
        let (router, sender) = router();
        let (_keep, cancelled) = oneshot::channel();
        let (seen_tx, mut seen_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(forward(
            router,
            request("/events"),
            cancelled,
            move |event| seen_tx.send(event).is_ok(),
        ));

        // The first message reaches the page before the second is even sent.
        assert!(sender.send("one".into()).await.is_ok());
        let first = tokio::time::timeout(Duration::from_secs(5), seen_rx.recv()).await;
        assert_eq!(
            first.ok().flatten(),
            Some(StreamEvent::Chunk {
                text: "data: one\n\n".into()
            })
        );
        assert!(sender.send("two".into()).await.is_ok());
        drop(sender);
        assert!(task.await.is_ok());

        let mut rest = Vec::new();
        while let Some(event) = seen_rx.recv().await {
            rest.push(event);
        }
        assert_eq!(
            rest,
            vec![
                StreamEvent::Chunk {
                    text: "data: two\n\n".into()
                },
                StreamEvent::End {
                    status: 200,
                    body: String::new()
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_failure_is_one_end_with_the_error_body() {
        let (router, _sender) = router();
        let (_keep, cancelled) = oneshot::channel();
        let mut seen = Vec::new();
        forward(router, request("/busy"), cancelled, |event| {
            seen.push(event);
            true
        })
        .await;
        assert_eq!(
            seen,
            vec![StreamEvent::End {
                status: 409,
                body: "{\"error\":\"busy\"}".into()
            }]
        );
    }

    #[tokio::test]
    async fn a_cancel_drops_the_body_and_the_job_sees_it() {
        let (router, sender) = router();
        let streams = Streams::new(router);
        let mut seen = Vec::new();
        let running = streams.run("job", "/events", "{}".into(), |event| {
            seen.push(event);
            true
        });
        let cancelling = async {
            assert!(sender.send("one".into()).await.is_ok());
            // Let the first message through, then cancel.
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(streams.cancel("job"));
        };
        let (ran, ()) = tokio::join!(running, cancelling);
        assert_eq!(ran, Ok(()));

        // No `end`: the page already rejected on its side.
        assert_eq!(
            seen,
            vec![StreamEvent::Chunk {
                text: "data: one\n\n".into()
            }]
        );
        // The job's sends now fail, as when a browser goes away.
        assert!(sender.is_closed());
        assert!(!streams.cancel("job"));
    }

    #[tokio::test]
    async fn a_finished_stream_is_forgotten() {
        let (router, sender) = router();
        drop(sender);
        let streams = Streams::new(router);
        let mut seen = Vec::new();
        let ran = streams
            .run("job", "/events", "{}".into(), |event| {
                seen.push(event);
                true
            })
            .await;
        assert_eq!(ran, Ok(()));
        assert_eq!(
            seen,
            vec![StreamEvent::End {
                status: 200,
                body: String::new()
            }]
        );
        assert!(!streams.cancel("job"));
    }

    #[tokio::test]
    async fn a_bad_path_is_refused_before_anything_runs() {
        let (router, _sender) = router();
        let streams = Streams::new(router);
        let ran = streams
            .run("job", "https://example.org/", "{}".into(), |_| true)
            .await;
        assert!(ran.is_err());
        assert!(!streams.cancel("job"));
    }

    #[tokio::test]
    async fn a_page_that_is_gone_stops_the_stream() {
        let (router, sender) = router();
        let (_keep, cancelled) = oneshot::channel();
        assert!(sender.send("one".into()).await.is_ok());
        let mut calls = 0;
        forward(router, request("/events"), cancelled, |_| {
            calls += 1;
            false
        })
        .await;
        assert_eq!(calls, 1);
        assert!(sender.is_closed());
    }
}
