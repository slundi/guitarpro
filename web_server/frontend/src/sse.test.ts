import { describe, expect, it } from "vitest";

import { parseSseChunk, readSseStream } from "./sse";

describe("parseSseChunk", () => {
  it("returns complete messages and keeps the rest", () => {
    const chunk = 'data: {"type":"progress","current":1}\n\ndata: {"type":"done"}\n\ndata: {"ty';
    const { messages, rest } = parseSseChunk(chunk);
    expect(messages).toEqual([{ type: "progress", current: 1 }, { type: "done" }]);
    expect(rest).toBe('data: {"ty');
    expect(parseSseChunk(`${rest}pe":"error"}\n\n`).messages).toEqual([{ type: "error" }]);
  });

  it("skips comments, blanks and non-JSON", () => {
    expect(parseSseChunk(": keep-alive\n\ndata: ping\n\ndata:\n\n").messages).toEqual([]);
  });

  it("reads data lines with or without the space", () => {
    expect(parseSseChunk('data:{"a":1}\n\n').messages).toEqual([{ a: 1 }]);
  });
});

/** A body that delivers `chunks` one read at a time. */
function streamOf(chunks: string[]): ReadableStream<Uint8Array> {
  const encoder = new TextEncoder();
  return new ReadableStream({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(encoder.encode(chunk));
      controller.close();
    },
  });
}

describe("readSseStream", () => {
  it("joins events split across reads", async () => {
    const seen: unknown[] = [];
    await readSseStream(
      streamOf(['data: {"type":"pro', 'gress"}\n', '\ndata: {"type":"result"}\n\n']),
      (message) => seen.push(message),
    );
    expect(seen).toEqual([{ type: "progress" }, { type: "result" }]);
  });

  it("splits a multi-byte character across reads safely", async () => {
    const bytes = new TextEncoder().encode('data: {"file":"été.gp5"}\n\n');
    const cut = bytes.indexOf(0xc3) + 1; // inside the first "é"
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(bytes.slice(0, cut));
        controller.enqueue(bytes.slice(cut));
        controller.close();
      },
    });
    const seen: unknown[] = [];
    await readSseStream(body, (message) => seen.push(message));
    expect(seen).toEqual([{ file: "été.gp5" }]);
  });

  it("drops an unfinished last event", async () => {
    const seen: unknown[] = [];
    await readSseStream(streamOf(['data: {"a":1}\n\ndata: {"b":2}']), (message) =>
      seen.push(message),
    );
    expect(seen).toEqual([{ a: 1 }]);
  });
});
