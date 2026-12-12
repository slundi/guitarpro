import { describe, expect, it } from "vitest";

import { postThroughFetch, postThroughIpc, type StreamEvent, type StreamIpc } from "./eventStream";

/** A fake desktop app: records the calls; `emit` plays the Rust side. */
function fakeIpc(): StreamIpc & {
  calls: Array<{ command: string; args: Record<string, unknown> }>;
  emit: (event: StreamEvent) => void;
  fail: (reason: unknown) => void;
} {
  let onEvent: ((event: StreamEvent) => void) | null = null;
  let rejectRequest: ((reason: unknown) => void) | null = null;
  const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
  return {
    calls,
    channel(handler) {
      onEvent = handler;
      return { fakeChannel: true };
    },
    invoke(command, args) {
      calls.push({ command, args });
      if (command === "stream_request") {
        return new Promise((_resolve, reject) => {
          rejectRequest = reject;
        });
      }
      return Promise.resolve(null);
    },
    emit: (event) => onEvent?.(event),
    fail: (reason) => rejectRequest?.(reason),
  };
}

describe("postThroughIpc", () => {
  it("sends the request with a channel and feeds each chunk as it comes", async () => {
    const ipc = fakeIpc();
    const seen: unknown[] = [];
    const done = postThroughIpc(ipc, "/api/index/rebuild", { full: true }, (message) =>
      seen.push(message),
    );

    expect(ipc.calls).toHaveLength(1);
    const { command, args } = ipc.calls[0];
    expect(command).toBe("stream_request");
    expect(args.path).toBe("/api/index/rebuild");
    expect(args.body).toBe('{"full":true}');
    expect(args.onEvent).toEqual({ fakeChannel: true });
    expect(typeof args.id).toBe("string");

    ipc.emit({ kind: "chunk", text: 'data: {"type":"progress","current":1}\n\n' });
    expect(seen).toEqual([{ type: "progress", current: 1 }]);
    // An event split across two chunks.
    ipc.emit({ kind: "chunk", text: 'data: {"type":' });
    ipc.emit({ kind: "chunk", text: '"done"}\n\n' });
    ipc.emit({ kind: "end", status: 200, body: "" });

    await expect(done).resolves.toBeNull();
    expect(seen).toEqual([{ type: "progress", current: 1 }, { type: "done" }]);
  });

  it("hands a failure back as a response", async () => {
    const ipc = fakeIpc();
    const done = postThroughIpc(ipc, "/api/index/rebuild", {}, () => undefined);
    ipc.emit({ kind: "end", status: 409, body: '{"error":"busy","detail":"x"}' });

    const failed = await done;
    expect(failed?.status).toBe(409);
    expect(failed?.ok).toBe(false);
    expect(await failed?.json()).toEqual({ error: "busy", detail: "x" });
  });

  it("rejects when the command fails", async () => {
    const ipc = fakeIpc();
    const done = postThroughIpc(ipc, "nope", {}, () => undefined);
    ipc.fail("not a path of the app: nope");
    await expect(done).rejects.toThrow("not a path of the app: nope");
  });

  it("aborting cancels the stream in the app and rejects with an AbortError", async () => {
    const ipc = fakeIpc();
    const controller = new AbortController();
    const seen: unknown[] = [];
    const done = postThroughIpc(ipc, "/api/duplicates", {}, (message) => seen.push(message), controller.signal);
    const id = ipc.calls[0].args.id;

    controller.abort();
    await expect(done).rejects.toMatchObject({ name: "AbortError" });
    expect(ipc.calls[1]).toEqual({ command: "cancel_stream", args: { id } });

    // Late events are ignored.
    ipc.emit({ kind: "chunk", text: 'data: {"a":1}\n\n' });
    expect(seen).toEqual([]);
  });

  it("does nothing when already aborted", async () => {
    const ipc = fakeIpc();
    const controller = new AbortController();
    controller.abort();
    await expect(
      postThroughIpc(ipc, "/api/duplicates", {}, () => undefined, controller.signal),
    ).rejects.toMatchObject({ name: "AbortError" });
    expect(ipc.calls).toEqual([]);
  });
});

/** A `fetch` answering with `response`, recording what it was asked. */
function fakeFetch(response: Response): typeof fetch & { requests: Array<[string, RequestInit]> } {
  const requests: Array<[string, RequestInit]> = [];
  const fetcher = (async (url: string, init: RequestInit) => {
    requests.push([url, init]);
    return response;
  }) as unknown as typeof fetch & { requests: Array<[string, RequestInit]> };
  fetcher.requests = requests;
  return fetcher;
}

describe("postThroughFetch", () => {
  it("posts JSON and reads the SSE body", async () => {
    const fetcher = fakeFetch(new Response('data: {"a":1}\n\ndata: {"b":2}\n\n'));
    const seen: unknown[] = [];
    const signal = new AbortController().signal;
    const result = await postThroughFetch(fetcher, "/api/duplicates", { dir: "x" }, (message) =>
      seen.push(message), signal);

    expect(result).toBeNull();
    expect(seen).toEqual([{ a: 1 }, { b: 2 }]);
    const [url, init] = fetcher.requests[0];
    expect(url).toBe("/api/duplicates");
    expect(init.method).toBe("POST");
    expect(init.body).toBe('{"dir":"x"}');
    expect(init.signal).toBe(signal);
  });

  it("returns a failed response untouched", async () => {
    const response = new Response('{"error":"busy"}', { status: 409 });
    const result = await postThroughFetch(fakeFetch(response), "/api/index/rebuild", {}, () => undefined);
    expect(result).toBe(response);
  });

  it("fails without a body", async () => {
    await expect(
      postThroughFetch(fakeFetch(new Response(null)), "/api/index/rebuild", {}, () => undefined),
    ).rejects.toThrow("no progress stream");
  });
});
