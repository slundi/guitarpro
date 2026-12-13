// What the server's library watcher (`watch = true`, `--watch`) changes,
// heard on `POST /api/library/events` (server-sent events; through the
// desktop app's channel there): each batch it indexed. The stream is
// followed for as long as the page lives, reconnecting when it ends.
//
// No DOM — vitest runs it on Node.

import { postEventStream } from "./eventStream";

/** A batch the watcher indexed: the counts under the root after it, the
 * files it read and removed, and those new to the library (not moved). */
export interface IndexedEvent {
  type: "indexed";
  files: number;
  failed: number;
  indexed: number;
  removed: number;
  added: number;
}

export type LibraryEvent = IndexedEvent;

export function isLibraryEvent(message: unknown): message is LibraryEvent {
  if (typeof message !== "object" || message === null) return false;
  const event = message as Record<string, unknown>;
  return event.type === "indexed" && typeof event.added === "number";
}

/** How the events are posted for (tests pass their own). */
export type EventPoster = (
  url: string,
  body: unknown,
  onMessage: (message: unknown) => void,
  signal?: AbortSignal,
) => Promise<Response | null>;

export interface FollowOptions {
  onEvent(event: LibraryEvent): void;
  /** The stream is back after a break: events may have been missed. */
  onReconnect?(): void;
  post?: EventPoster;
  /** The first wait before reconnecting; doubled after each failure in a
   * row, up to `maxRetryMs`. */
  retryMs?: number;
  maxRetryMs?: number;
}

export const LIBRARY_EVENTS_URL = "/api/library/events";

/** Follow the library events until the returned function is called. */
export function followLibraryEvents(options: FollowOptions): () => void {
  const post = options.post ?? postEventStream;
  const firstRetry = options.retryMs ?? 2_000;
  const maxRetry = options.maxRetryMs ?? 60_000;
  const controller = new AbortController();
  let retry = firstRetry;
  let connections = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;

  const connect = (): void => {
    timer = null;
    if (controller.signal.aborted) return;
    connections += 1;
    if (connections > 1) options.onReconnect?.();
    let heard = false;
    const onMessage = (message: unknown): void => {
      if (!heard) {
        heard = true;
        retry = firstRetry;
      }
      if (isLibraryEvent(message)) options.onEvent(message);
    };
    post(LIBRARY_EVENTS_URL, {}, onMessage, controller.signal)
      .catch(() => null)
      .then(() => {
        if (controller.signal.aborted) return;
        // Ended (the server restarted, a proxy closed it) or failed.
        timer = setTimeout(connect, retry);
        retry = Math.min(retry * 2, maxRetry);
      });
  };
  connect();
  return () => {
    controller.abort();
    if (timer !== null) clearTimeout(timer);
  };
}
