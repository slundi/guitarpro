// POST requests whose answer streams progress as server-sent events: index
// runs and the duplicate scan.
//
// In a browser: `fetch` and a body reader. In the desktop app the page is
// served from a custom scheme whose responses arrive in one piece, so the
// request goes through the app's `stream_request` command instead, which
// forwards each chunk of the same response on a Tauri `Channel`.
//
// No DOM — vitest runs it on Node with a fake IPC.

import { Channel, invoke, isTauri } from "@tauri-apps/api/core";

import { readSseStream, sseFeeder } from "./sse";

/** What the desktop app sends on the channel: the body's chunks, then one
 * `end` (a failure is only an `end` carrying the error body). */
export type StreamEvent =
  | { kind: "chunk"; text: string }
  | { kind: "end"; status: number; body: string };

/** The two Tauri calls the IPC transport needs. */
export interface StreamIpc {
  invoke(command: string, args: Record<string, unknown>): Promise<unknown>;
  /** A channel to pass in `args`, calling `onEvent` with each event. */
  channel(onEvent: (event: StreamEvent) => void): unknown;
}

type OnMessage = (message: unknown) => void;

const tauriIpc: StreamIpc = {
  invoke: (command, args) => invoke(command, args),
  channel: (onEvent) => new Channel<StreamEvent>(onEvent),
};

/** POST `body` as JSON to `url`, calling `onMessage` with each event's
 * payload until the stream ends. Resolves with `null` once it has ended,
 * or with the failed (non-2xx) response for the caller to read; rejects
 * with an `AbortError` when `signal` aborts, which stops the job. */
export function postEventStream(
  url: string,
  body: unknown,
  onMessage: OnMessage,
  signal?: AbortSignal,
): Promise<Response | null> {
  return isTauri()
    ? postThroughIpc(tauriIpc, url, body, onMessage, signal)
    : postThroughFetch(fetch, url, body, onMessage, signal);
}

/** The browser transport. */
export async function postThroughFetch(
  fetcher: typeof fetch,
  url: string,
  body: unknown,
  onMessage: OnMessage,
  signal?: AbortSignal,
): Promise<Response | null> {
  const res = await fetcher(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal,
  });
  if (!res.ok) return res;
  if (!res.body) throw new Error("The server sent no progress stream");
  await readSseStream(res.body, onMessage);
  return null;
}

function abortError(): DOMException {
  return new DOMException("The stream was aborted", "AbortError");
}

/** The desktop app transport. */
export function postThroughIpc(
  ipc: StreamIpc,
  url: string,
  body: unknown,
  onMessage: OnMessage,
  signal?: AbortSignal,
): Promise<Response | null> {
  if (signal?.aborted) return Promise.reject(abortError());
  const id = crypto.randomUUID();
  const feed = sseFeeder(onMessage);

  return new Promise((resolve, reject) => {
    let settled = false;
    const settle = (finish: () => void): void => {
      if (settled) return;
      settled = true;
      signal?.removeEventListener("abort", onAbort);
      finish();
    };
    const onAbort = (): void => {
      ipc.invoke("cancel_stream", { id }).catch(() => undefined);
      settle(() => reject(abortError()));
    };
    signal?.addEventListener("abort", onAbort, { once: true });

    const channel = ipc.channel((event) => {
      if (settled) return;
      if (event.kind === "chunk") {
        feed(event.text);
      } else if (event.status >= 200 && event.status < 300) {
        settle(() => resolve(null));
      } else {
        const failed = new Response(event.body, {
          status: event.status,
          headers: { "Content-Type": "application/json" },
        });
        settle(() => resolve(failed));
      }
    });
    ipc
      .invoke("stream_request", { id, path: url, body: JSON.stringify(body), onEvent: channel })
      .catch((err: unknown) =>
        settle(() => reject(err instanceof Error ? err : new Error(String(err)))),
      );
  });
}
