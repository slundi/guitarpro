# MusicBrainz metadata — Roadmap

Goal: richer metadata for a library of 170k+ scores — a small cover for the
open score, artist details (links, country, type, genres), album and song
details (year, length, genres), and a better search (canonical names, genres,
years) — from MusicBrainz, through its API and its JSON dumps.

Status (2026-12-05): phases 1–3 done; phases 4–6 planned.

## Decisions

- **Two sources, one cache**: the MusicBrainz API (`reqwest`) and the JSON
  dumps (`lzma-rs` + `tar` + `serde_json`, one entity per line) both fill the
  same local database; the UI only reads that database.
- **What is kept** — artist: name, type (person, group, orchestra, choir,
  character, other), country and area, genres, external links; album
  (optional): title, year, primary type, genres, external links; song: title,
  year, length, genres.
- **User-Agent**: `scorelib/<version> ( https://codeberg.org/slundi/scorelib )`,
  the version from `CARGO_PKG_VERSION`. MusicBrainz asks for an
  `Application/version ( contact )` agent and accepts a URL as the contact.
- **The crawler runs**: when a score is opened (if it isn't in the cache yet),
  after a search (only the files of the page shown), when a score is added to
  favorites, and when started by hand (the whole library). Never on its own at
  startup.
- **Year**: the year the song was first released (its MusicBrainz recording's
  earliest release); none ("Unknown year") when the file has no MusicBrainz
  match.
- **Genres only**: MusicBrainz genres (a curated list), not the free-form tags.
- **The server streams the dumps** from
  `https://data.metabrainz.org/pub/musicbrainz/data/json-dumps/` straight into
  the importer: nothing is written to disk but the kept rows (phase 4).

## What was checked (2026-12-05)

On `data.metabrainz.org/.../json-dumps/20261202-001001/`:

| File                   | Compressed | Uncompressed (est., ×11 like `recording`) |
| ---------------------- | ---------- | ----------------------------------------- |
| `artist.tar.xz`        | 2 GB       | ~20 GB                                    |
| `release-group.tar.xz` | 1 GB       | ~10 GB                                    |
| `release.tar.xz`       | 23 GB      | ~250 GB                                   |
| `recording.tar.xz`     | 34 MB      | 371 MiB (measured)                        |

- **Recordings live in `release.tar.xz`** (under media → tracks).
  `recording.tar.xz` only holds standalone recordings (159k), so song titles
  need the 23 GB file.
- **Archive layout**: `TIMESTAMP`, `COPYING`, `README`,
  `REPLICATION_SEQUENCE`, `SCHEMA_SEQUENCE`, `JSON_DUMPS_SCHEMA_NUMBER` and
  `mbdump/<entity>`: one JSON document per line. The longest line in
  `recording` is 120 KB; a release with many tracks will be longer.
- **xz blocks of 24 MiB** (`xz -lvv recording.tar.xz`: 16 blocks, LZMA2
  dictionary 8 MiB): compressed multi-threaded. Small files are one block.
- **Fields seen in the first lines of each file**:
  - artist: `name`, `sort-name`, `type`, `country`, `area`, `begin-area`,
    `life-span`, `genres`, `tags`, `aliases`, `relations` (URL relations:
    `discogs`, `wikidata`, `official homepage`, `biography`…)
  - release-group: `title`, `primary-type`, `secondary-types`,
    `first-release-date`, `genres`, `artist-credit`, `relations`
  - release: `title`, `date`, `country`, `release-group` (with
    `first-release-date`), `cover-art-archive` (`front`, `count`…), `media` →
    `tracks` → `recording` (`id`, `title`, `length` in ms, `genres`,
    `artist-credit`)
  - **a recording has no year**: it's the earliest `first-release-date` of the
    release groups containing it, computed during the import.
- **Covers aren't in any dump**: the Cover Art Archive serves them
  (`coverartarchive.org/release-group/<mbid>/front-250`, or `release/<mbid>`).
- **License**: the dumps are CC0 (`COPYING`). Cover images belong to their
  rights holders: fine to show in your own library, not to redistribute.
- **Finding the latest dump**: `json-dumps/LATEST` holds the folder name
  (`20261202-001001\n`); two dated folders were listed (28 Nov, 2 Dec).
  Each folder has `SHA256SUMS` (`<hex> *<file>` per line). The server answers
  range requests (`206 Partial Content`): the xz index at the end of a file can
  be read without downloading the file.

### Streaming `.tar.xz` with a few tens of MB of RAM

Yes: nothing is extracted to disk first, and nothing is held whole in memory,
**provided the archive has small xz blocks**:

- `lzma_rs::xz_decompress(&mut BufRead, &mut Write)` decodes **one whole xz
  block into a `Vec`**, checks its CRC, then writes it with one `write_all`.
  Memory is about one block, not the archive.
- Measured on `recording.tar.xz` (371 MiB uncompressed): **86 MiB/s on one
  thread, peak RSS 50 MB**, each write 24 MiB. The `xz` tool (liblzma,
  parallel blocks) takes 0.3 s for the same file.
- A file compressed single-threaded is **one block**: `lzma-rs` would then
  hold all of it (~250 GB for `release`). Before streaming a file, the
  importer fetches its last bytes (a range request), reads the xz stream
  footer and index (the unpacked size of each block) and refuses blocks over
  256 MiB instead of running out of memory.
- The compressed bytes come **straight from HTTP**, never from disk. The
  async `reqwest` body is fed through a bounded channel to the decoding
  thread, which hashes it (SHA-256) on the way.
- `lzma-rs` pushes into a `Write`, `tar` pulls from a `Read`: they are joined
  by a second bounded channel, so memory stays bounded:

```text
reqwest body stream ─► bounded channel ─► HttpReader ─► Sha256 tee     (async task)
                                                     ─► lzma_rs::xz_decompress
                                                     ─► ChunkWriter        (thread 1)
                                                │ bounded channel of 1 MiB chunks
                                                ▼
            ChannelReader ─► tar::Archive ─► entry "mbdump/<entity>"     (thread 2)
                         ─► BufReader::read_line ─► serde_json::from_str::<Entity>
                         ─► keep or skip ─► batched SQLite inserts (staging tables)
```

`ChunkWriter` splits each 24 MiB write into 1 MiB chunks and blocks when the
channel is full, which also slows the download down to the decoding speed:
peak ≈ one xz block + the two channels + the longest line (est. under
100 MB). `Entity` types declare only the fields kept, so `serde_json` skips
the rest without building it.

Estimated time with one thread (decompression alone): release ~50 min,
artist ~4 min, release-group ~2 min; plus JSON parsing. Measured on the real
files in phase 4. Decoding blocks in parallel is possible later (each block is
independent), not needed at first.

## Data: `musicbrainz.db`

A database of its own in the user **data** folder (beside `library.db`):
filling it takes hours, so it must survive an index rebuild
(`index.db` is a cache). Folded keys use `fold()` (search suggestions:
lower case, no accents, NFKD).

| Table             | Columns                                                                                                                                                                                  |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `mb_artist`       | `mbid` PK, `name`, `sort_name`, `name_folded`, `type`, `country`, `area`, `genres` (JSON `[name]`, by count), `links` (JSON `[{type, url}]`), `source` (api / dump), `fetched_at`        |
| `mb_artist_alias` | `artist_mbid`, `alias_folded`: so "Guns N Roses" finds "Guns N' Roses"                                                                                                                   |
| `mb_album`        | release group: `mbid` PK, `artist_mbid`, `title`, `title_folded`, `primary_type`, `year`, `genres`, `links`, `cover_release_mbid` (a release with a front cover), `source`, `fetched_at` |
| `mb_song`         | recording: `mbid` PK, `artist_mbid`, `title`, `title_folded`, `length_ms`, `year`, `genres`, `album_mbid` (the earliest), `source`, `fetched_at`                                         |
| `lookup`          | `kind` (artist / album / song), `key` (folded text), `result_mbid` or NULL (no match), `score`, `looked_up_at`: no question asked twice; a no match is asked again after 90 days         |
| `file_match`      | `path` PK, `artist_mbid`, `album_mbid`, `song_mbid`, `confidence` (0–100), `chosen_by` (auto / user), `matched_at`                                                                       |
| `job`             | the crawler's queue: `path`, `priority`, `queued_at`; survives a restart                                                                                                                 |
| `cover`           | `album_mbid` PK, `file` (in the cache folder), `missing` (no art), `fetched_at`                                                                                                          |
| `meta`            | dump date imported, schema version                                                                                                                                                       |

Covers: 250 px thumbnails in the user **cache** folder
(`guitar-io/covers/<mbid>.jpg`, ~20–30 KB each: 20k albums ≈ 0.5 GB), with a
size cap.

## Matching a file

From the index's `artist`, `album`, `title`, folded:

1. **Artist**: exact folded name or alias; if several, the one with most
   albums or songs matching this library. None → no match (the rest is
   skipped: no artist, no guess).
2. **Album** (when the file has one): that artist's albums, folded title
   equal, else contained either way ("Master of Puppets (Remastered)").
3. **Song**: that artist's songs, folded title equal after removing
   decorations ("(live)", "- remastered 2011", "[tab]"). Several → the one on
   the matched album, else the earliest.
4. **Confidence** (0–100): exact matches score high, containment lower. Below
   60, kept as "unsure": not shown as fact, and offered in the correction UI.
5. A choice made by hand (`chosen_by = user`) is never overwritten.

## Phases

### 1. Foundations ✅

- [x] `musicbrainz.db` ([`store/musicbrainz/`](../web_server/src/store/musicbrainz/)):
      the tables above as migration 1 (user data: migrated, never emptied; a
      newer version is refused), WAL mode, in the user data folder.
      `--musicbrainz <path>` / `--no-musicbrainz`, `musicbrainz = "path"` /
      `musicbrainz = false` in `score_server.toml` (relative to the config); an
      explicit path must open, the default one only warns. The index and
      MusicBrainz share one setting type (`store::DbSetting` /
      `choose_location`)
- [x] Keys ([`keys.rs`](../web_server/src/store/musicbrainz/keys.rs)):
      `artist_key` (no leading "the " / trailing ", the"), `title_key` (no
      track number "01 - ", no trailing decoration group or " - …" with a
      version/source word or only numbers), `pair_key`; folded, "&" = "and",
      letters and digits only (any script). Kept on purpose: "(Part 2)",
      "(I Can't Get No) …", " - <artist>" (not a decoration word)
- [x] `GET /api/musicbrainz/status`: `enabled`, artists, albums, songs,
      files matched under the root, unsure (automatic, confidence < 60),
      queued, last dump (`folder`, `imported_at`); a Settings line
      ([`src/musicbrainz.ts`](../web_server/frontend/src/musicbrainz.ts))
- [x] NixOS module: `settings.musicbrainz` (default
      `/var/lib/guitar-io/musicbrainz.db`, or `false`), absolute-path check,
      writable when outside the service folders; eval cases

### 2. API crawler ✅

- [x] Client ([`service/musicbrainz/client.rs`](../web_server/src/service/musicbrainz/client.rs)):
      `reqwest` with rustls and **ring** (rustls' default aws-lc doesn't
      cross-compile for Windows here; `ring::default_provider` is deprecated
      only for lacking post-quantum key exchange), the User-Agent above, one
      request at a time for the whole server, **1.1 s apart** (MusicBrainz
      answered 503 to requests 1.3 s apart while busy, `x-ratelimit-zone:
      global`), a 503 waits for `Retry-After` or a pause doubling from 2 s
      (6 tries), 30 s timeout
- [x] Per file ([`crawler.rs`](../web_server/src/service/musicbrainz/crawler.rs)),
      the cache first (`lookup`, then the `mb_*` tables), nothing guessed
      without an artist:
  - song: recording search with the **search title** (`keys::search_title`:
    decorations and track number removed, ´ ’ `as ', else as written:
    "All God´s People" found nothing as typed),`AND status:official`,
    limit 25 (any status when nothing official)
  - artist (once): from the song, else a known one by key, else an artist
    search; then a lookup `inc=url-rels+genres+aliases`
  - album (once): the file's (a release of the song, else a release-group
    search `arid:`), else the song's; then a lookup `inc=genres+url-rels`
  - song genres (`inc=genres`): **only for opened and starred scores**
    (recordings rarely have genres; the UI falls back to the album's, then
    the artist's)
- [x] Choosing ([`pick.rs`](../web_server/src/service/musicbrainz/pick.rs),
      tested on real answers): a song is many recordings (18 official for
      Queen's "Innuendo"); its **year** is the earliest first release among
      the matching ones, its **album** the file's if a release is it, else
      the earliest official studio album (no compilation / live), its
      recording the one on that album. Confidence: exact artist and title 90,
      a contained title 70, credited under another name 55 (unsure); the
      file's album +10 found, −5 not; artist alone 75 (65 when the song
      wasn't found)
- [x] Queue (migration 2: `job` keeps the file's artist, album, title;
      `mb_song.genres_fetched`): **score opened** (40) > **starred** (30) >
      **search page** (20: the hits shown, unmatched) > **library run** (10:
      indexed files not matched, favorites first, then by artist). A file
      queued again keeps the higher priority; matched files are skipped
      below "starred". The triggers queue in the background (the request
      doesn't wait); the queue survives a restart
- [x] `POST /api/musicbrainz/crawl { action: "start" | "stop" }` (stop only
      drops the library run's files). Progress: `/api/musicbrainz/status`
      has a `crawler` part (busy, current file, done, last error, library
      files queued, requests), **polled** every 2 s by Settings while it works
      (not SSE as planned: the crawler outlives any request)
- [x] Settings: the crawler's line, "Look up the whole library" / "Stop"
- [x] A network failure or a busy MusicBrainz keeps the file queued (the next
      try waits 30 s, doubling up to 10 min); a refused query drops it
- [x] Live check (2026-12-05): opening Queen "All God´s People" (album
      Innuendo) matched artist, album and song at confidence 100 (1991,
      3:55, album genres); 11 requests, 7 of them 503 retries
- Cost: about 2 requests per distinct artist, 1–2 per distinct album, 1 per
  distinct song (2 opened / starred). To size it for this library:
  `SELECT count(DISTINCT artist), count(DISTINCT artist || '|' || album), count(DISTINCT artist || '|' || title) FROM files;`
  (e.g. 30k artists + 40k albums + 120k songs ≈ 270k requests ≈ 3.5 days at
  1.1 s, more while MusicBrainz is busy: the reason for phase 4)

### 3. Covers and score details in the UI ✅

- [x] Cover Art Archive ([`covers.rs`](../web_server/src/service/musicbrainz/covers.rs)):
      `release-group/<mbid>/front-250` (a 307 to an archive.org JPEG, ~20 KB,
      ~1.4 s), else `release/<cover_release_mbid>/front-250` when an import
      knows one; its own throttle (250 ms apart); one fetch per album at a
      time (rows ask at once); "no cover" (404) remembered 90 days; written
      whole then renamed. **Only albums the database knows** are fetched (no
      open image proxy); ids checked (36 characters, hex and dashes)
- [x] Covers in `guitar-io/covers/` (user cache folder), **capped at 1 GiB**
      (`cover_cache_mb` in `score_server.toml`): past it, the covers fetched
      longest ago are dropped (migration 3: `cover.bytes`); a dropped or
      deleted file is fetched again when shown
- [x] `GET /api/musicbrainz/cover/<album_mbid>`: the image, cached 30 days by
      the browser; 404 without a cover, 503 when MusicBrainz is off or the
      archive unreachable
- [x] `GET /api/score/{id}/musicbrainz` (a route of its own rather than in
      `/info`): `state` (off, none, queued, looking, matched), confidence,
      unsure, chosen by hand, artist (type, country, area, genres, links),
      album (type, year, genres, links), song (first year, length, genres)
- [x] Search hits, favorites and licks carry `cover` (their album, unless it
      has no cover); recent files don't
- [x] Score bar: the cover beside the title (a pulsing ♪ while the lookup is
      queued or going, polled every 3 s for up to 5 min); clicking it or the
      title opens a popover: the cover, the artist (type, flag and area,
      genres, links: Homepage, Wikidata, Wikipedia, Discogs, AllMusic…, http
      only), the album, the song (first released, length, genres, else the
      album's or the artist's, said so), "unsure match" below 60
- [x] Rows: a 34 px cover (lazy loaded; an empty box keeps rows aligned)
- [x] Fixed on the way: alphaTab's cursors (`z-index: 1000`) were drawn over
      the score bar's menus (`isolation: isolate` on the score container)
- [x] Live check (2026-12-05): Queen's "All God´s People" shows Innuendo's
      cover and the popover; the cover is kept in the folder

### 4. Dump importer

- **Which dump**: read `json-dumps/LATEST`; nothing to do when that dump is
  the one imported (`meta`). Fetch its `SHA256SUMS`; the three files needed are
  `artist.tar.xz`, `release-group.tar.xz` and `release.tar.xz` (~26 GB in all)
- **Streamed, no disk**: each file goes from HTTP into its pass (pipeline
  above); its SHA-256 is computed on the way and checked once the file ends.
  A mismatch throws that pass away (its staging table emptied) and the import
  stops with an error
- **An interrupted transfer restarts that pass** from the start of its file
  (the decoder can't resume mid-stream): up to ~50 min of decoding lost on
  `release.tar.xz`, which decodes slower than it downloads. Passes already
  finished keep their staging tables, so a retry starts at the failed pass
- `POST /api/musicbrainz/import`: started by hand from Settings; progress
  (pass, MB received, lines read, rows kept) as SSE; the status says when a
  newer dump than the imported one is out
- Pass 1 — **artists** whose folded name or alias is an artist of this
  library (a set of folded names from the index, a few MB) → `mb_artist`
- Pass 2 — **release groups** credited to a kept artist → `mb_album`
- Pass 3 — **releases** credited to a kept artist → `mb_song` (title, length,
  genres; year = earliest release-group year seen), `cover_release_mbid`
  (a release with `cover-art-archive.front`)
- Kept rows only: from ~280 GB of JSON down to MB or a few GB
- Written to staging tables, swapped in once the three passes succeeded (a
  failed import keeps the old data); `source = dump`, newer API rows kept
- Then every file is matched locally (no request); the API is only for what
  the dump didn't have, and covers
- Before decoding: the xz block check from the file's last bytes (refuse
  blocks over 256 MiB)
- Benchmark on the real files: time, peak RSS and download rate per pass

### 5. Search

- Canonical names: a file's matched artist and album in the free text search
  (aliases too) and in the suggestions
- New filters: genre, artist type, country
- Group by year with the song's first release year (MusicBrainz) only;
  without a match, "Unknown year": the search connection attaches
  `musicbrainz.db` (`ATTACH … AS mb`) and joins `file_match` by path. The
  index's `files.year` (from the copyright text) then no longer groups; it can
  still help matching (two recordings of a title: the one of that year)
- Hits show the matched song's year and length

### 6. Corrections

- On the score popover: "Not this?" lists the other candidates (artist,
  album, song) with their confidence, and a search box; a choice is
  `chosen_by = user`
- "Unsure" matches listed in Settings to review

## Dependencies to add

- Added in phase 2: `reqwest` (`rustls-no-provider`, `gzip`, `query`),
  `rustls` (`ring`). New license in the tree: `webpki-root-certs`
  (CDLA-Permissive-2.0, Mozilla's root certificates, via reqwest's verifier),
  not on `deny.toml`'s allow list
- To add: `lzma-rs`, `tar`, `sha2`; licenses to check with `cargo deny` (fix
  `deny.toml`'s obsolete `unlicensed` and `notice` keys first)
- Already there: `tokio`, `serde_json`, `rusqlite`, `unicode-normalization`

## Answered (2026-12-05)

1. Opening a score looks it up when it isn't in the cache.
2. Year: the song's first release year; none without a MusicBrainz match.
3. The server fetches the dumps itself, streaming them into the importer
   (nothing on disk; checksum checked at the end, the pass thrown away on a
   mismatch; an interrupted transfer restarts that pass).
4. Genres only.
5. A search queues only the hits shown.

No open question left.
