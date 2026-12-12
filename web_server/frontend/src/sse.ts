// Server-sent events from a `fetch` response body: the index runs and the
// duplicate scan stream their progress this way (`POST` can't use
// `EventSource`).
//
// No DOM — vitest runs it on Node's own streams.

/** The JSON `data:` payloads of complete SSE messages in `buffer`, and the
 * incomplete rest to keep for the next chunk. */
export function parseSseChunk(buffer: string): { messages: unknown[]; rest: string } {
  const blocks = buffer.split("\n\n");
  const rest = blocks.pop() ?? "";
  const messages: unknown[] = [];
  for (const block of blocks) {
    for (const line of block.split("\n")) {
      if (!line.startsWith("data:")) continue;
      const raw = line.slice(5).trim();
      if (!raw) continue;
      try {
        messages.push(JSON.parse(raw));
      } catch {
        // Not JSON (e.g. a keep-alive): skip it.
      }
    }
  }
  return { messages, rest };
}

/** A function to hand the stream's text to, piece by piece: it calls
 * `onMessage` with each event's payload once the event is complete. */
export function sseFeeder(onMessage: (message: unknown) => void): (text: string) => void {
  let buffer = "";
  return (text) => {
    buffer += text;
    const parsed = parseSseChunk(buffer);
    buffer = parsed.rest;
    for (const message of parsed.messages) onMessage(message);
  };
}

/** Read `body` to its end, calling `onMessage` with each event's payload. */
export async function readSseStream(
  body: ReadableStream<Uint8Array>,
  onMessage: (message: unknown) => void,
): Promise<void> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  const feed = sseFeeder(onMessage);
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    feed(decoder.decode(value, { stream: true }));
  }
}
