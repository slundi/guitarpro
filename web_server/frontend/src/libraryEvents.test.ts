import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { type EventPoster, type LibraryEvent, LIBRARY_EVENTS_URL, followLibraryEvents, isLibraryEvent } from "./libraryEvents";

const indexed: LibraryEvent = { type: "indexed", files: 3, failed: 0, indexed: 1, removed: 0, added: 1 };

/** A poster whose streams the test drives: each call is a connection. */
function fakePoster() {
  const connections: Array<{
    url: string;
    send(message: unknown): void;
    end(): void;
    fail(): void;
    signal?: AbortSignal;
  }> = [];
  const post: EventPoster = (url, _body, onMessage, signal) =>
    new Promise((resolve, reject) => {
      connections.push({
        url,
        send: onMessage,
        end: () => resolve(null),
        fail: () => reject(new Error("network")),
        signal,
      });
    });
  return { post, connections };
}

describe("library events", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("tells events from other messages", () => {
    expect(isLibraryEvent(indexed)).toBe(true);
    expect(isLibraryEvent({ type: "indexed" })).toBe(false);
    expect(isLibraryEvent({ type: "progress", added: 1 })).toBe(false);
    expect(isLibraryEvent(null)).toBe(false);
    expect(isLibraryEvent("indexed")).toBe(false);
  });

  it("hands on events and reconnects, waiting longer after each failure", async () => {
    const { post, connections } = fakePoster();
    const heard: LibraryEvent[] = [];
    let reconnects = 0;
    const stop = followLibraryEvents({
      post,
      onEvent: (event) => heard.push(event),
      onReconnect: () => (reconnects += 1),
      retryMs: 100,
      maxRetryMs: 300,
    });
    expect(connections).toHaveLength(1);
    expect(connections[0]?.url).toBe(LIBRARY_EVENTS_URL);
    connections[0]?.send(indexed);
    connections[0]?.send({ unrelated: true });
    expect(heard).toEqual([indexed]);

    connections[0]?.end();
    await vi.advanceTimersByTimeAsync(99);
    expect(connections).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(connections).toHaveLength(2);
    expect(reconnects).toBe(1);

    // Failures in a row: 200, then at most 300.
    connections[1]?.fail();
    await vi.advanceTimersByTimeAsync(199);
    expect(connections).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(1);
    connections[2]?.fail();
    await vi.advanceTimersByTimeAsync(300);
    expect(connections).toHaveLength(4);

    // Heard from again: the next wait is the first one.
    connections[3]?.send(indexed);
    connections[3]?.end();
    await vi.advanceTimersByTimeAsync(100);
    expect(connections).toHaveLength(5);

    stop();
    expect(connections[4]?.signal?.aborted).toBe(true);
    connections[4]?.end();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(connections).toHaveLength(5);
  });

  it("stops a reconnection that is waiting", async () => {
    const { post, connections } = fakePoster();
    const stop = followLibraryEvents({ post, onEvent: () => undefined, retryMs: 100 });
    connections[0]?.end();
    await vi.advanceTimersByTimeAsync(0);
    stop();
    await vi.advanceTimersByTimeAsync(1_000);
    expect(connections).toHaveLength(1);
  });
});
