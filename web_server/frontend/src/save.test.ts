import { describe, expect, it } from "vitest";

import { type Invoker, downloadUrl, fileNameFromDisposition, saveFromUrl, saveThroughApp, trackFileName } from "./save";

describe("trackFileName", () => {
  it("joins the title and the track, without forbidden characters", () => {
    expect(trackFileName("AC/DC: Live", "Lead?", "txt")).toBe("AC DC Live - Lead.txt");
    expect(trackFileName("Song", " ", "txt")).toBe("Song.txt");
    expect(trackFileName("..", "Bass", "txt")).toBe("score - Bass.txt");
  });
});

describe("saveThroughApp", () => {
  it("sends the bytes as the body and the name percent-encoded", async () => {
    const calls: Array<Parameters<Invoker>> = [];
    const invoker: Invoker = async (...args) => {
      calls.push(args);
      return "/home/me/Downloads/Été 1.gp5";
    };
    const saved = await saveThroughApp(invoker, new Blob([new Uint8Array([1, 2, 3])]), "Été 1.gp5");

    expect(saved).toBe("/home/me/Downloads/Été 1.gp5");
    const [command, payload, options] = calls[0];
    expect(command).toBe("save_download");
    expect([...payload]).toEqual([1, 2, 3]);
    expect(options.headers["X-File-Name"]).toBe("%C3%89t%C3%A9%201.gp5");
  });

  it("passes the app's error on", async () => {
    const invoker: Invoker = async () => {
      throw new Error("cannot save the file: disk full");
    };
    await expect(saveThroughApp(invoker, new Blob(["x"]), "a.txt")).rejects.toThrow("disk full");
  });
});

describe("fileNameFromDisposition", () => {
  it("reads the quoted file name", () => {
    expect(fileNameFromDisposition('attachment; filename="My.Song.gp5"', "x")).toBe("My.Song.gp5");
  });

  it("falls back without one", () => {
    expect(fileNameFromDisposition(null, "extracted.gp5")).toBe("extracted.gp5");
    expect(fileNameFromDisposition("attachment", "score")).toBe("score");
  });
});

describe("saveFromUrl", () => {
  it("saves the answer under the server's name", async () => {
    const saved: Array<[string, string]> = [];
    const fetcher = (async () =>
      new Response("GP5 bytes", {
        headers: { "Content-Disposition": 'attachment; filename="song.gp5"' },
      })) as unknown as typeof fetch;
    const result = await saveFromUrl("/api/score/1/download?format=gp5", "score", fetcher, async (blob, name) => {
      saved.push([await blob.text(), name]);
    });
    expect(result).toBeNull();
    expect(saved).toEqual([["GP5 bytes", "song.gp5"]]);
  });

  it("hands a failure back without saving", async () => {
    const failed = new Response('{"error":"gone"}', { status: 404 });
    const fetcher = (async () => failed) as unknown as typeof fetch;
    let called = false;
    const result = await saveFromUrl("/x", "score", fetcher, async () => {
      called = true;
    });
    expect(result).toBe(failed);
    expect(called).toBe(false);
  });
});

describe("downloadUrl", () => {
  it("names the format, the tracks in their order and the lyrics", () => {
    expect(downloadUrl("ab", "gp5")).toBe("/api/score/ab/download?format=gp5");
    expect(downloadUrl("ab", "pdf", [2, 0])).toBe("/api/score/ab/download?format=pdf&tracks=2%2C0");
    expect(downloadUrl("ab", "ly", [1], "1:0")).toBe(
      "/api/score/ab/download?format=ly&tracks=1&lyrics_from=1%3A0",
    );
  });
});
