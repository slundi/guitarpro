# MusicBrainz metadata — Roadmap

Goal: richer metadata for a library of 170k+ scores — a small cover for the
open score, artist details (links, country, type, genres), album and song
details (year, length, genres), and a better search (canonical names, genres,
years) — from MusicBrainz, through its API and its JSON dumps.

Status (2026-12-05): phases 1–6 done.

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
peak ≈ one xz block + the two channels + the longest line. `Entity` types
declare only the fields kept, so `serde_json` skips the rest without building
it.

Measured in phase 4 (full import, 2026-12-05): **peak RSS 226 MB** for the
whole server (12 MB idle), so the import adds ~215 MB: lzma-rs holds a
24 MiB block and its 8 MiB dictionary, plus the queues and the allocator's
arenas. The estimate was "under 100 MB". It stays flat through the 373 GB
release file. Time: **67 min** with one decoding thread (see phase 4).
Decoding blocks in parallel is possible later, since each block is
independent.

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

Covers: 250 px thumbnails shrunk to 192 px JPEGs (q85, center-cropped: the
biggest box is 96 CSS px, ×2 for 2× screens) in the user **cache** folder
(`guitar-io/covers/<mbid>.jpg`), with a size cap. Covers kept before the
shrink stay 250 px until evicted.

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
      time (rows ask at once); "no cover" (404) remembered 90 days; shrunk
      to a 192 px JPEG (`image` crate; kept as it came when it can't be
      decoded); written whole then renamed. **Only albums the database knows** are fetched (no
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

### 4. Dump importer ✅

- [x] **Which dump** ([`dump/import.rs`](../web_server/src/service/musicbrainz/dump/import.rs)):
      `json-dumps/LATEST`; nothing to do when that dump is the one imported
      (`meta`). Then its `SHA256SUMS`, for `artist.tar.xz`,
      `release-group.tar.xz` and `release.tar.xz` (27 GB in all)
- [x] **Before decoding** ([`dump/xz_index.rs`](../web_server/src/service/musicbrainz/dump/xz_index.rs)):
      two range requests read the xz footer and index. Blocks over 256 MiB
      are refused, because lzma-rs holds a whole block. Real files: artist
      715 blocks (18.0 GB unpacked), release-group 756 (19.0 GB), release
      14,842 (373.5 GB), none over 24 MiB
- [x] **Streamed, no disk** ([`dump/stream.rs`](../web_server/src/service/musicbrainz/dump/stream.rs)):
      the pipeline above, SHA-256 on the way, checked once the file ends
      (the rest of the stream after the tar's end is hashed too). On a
      mismatch, that pass's staging rows are emptied and the import stops
      with an error
- [x] **An interrupted transfer restarts that pass** from the start of its
      file: up to 3 tries, 30 s apart, for network errors only. A cut is
      told apart from a corrupt xz even though lzma-rs wraps it as its own
      error. Passes already finished keep their staging rows (`meta`:
      `import_folder`, `import_passes`), so a later import of the same dump
      starts at the failed pass
- [x] Passes ([`dump/entities.rs`](../web_server/src/service/musicbrainz/dump/entities.rs),
      tested on real dump lines), into staging tables (migration 4,
      [`store/musicbrainz/stage.rs`](../web_server/src/store/musicbrainz/stage.rs)),
      in batches of 5,000 rows per transaction:
  - **artists** whose name, sort name or alias has the key of an artist of
    the library → `stage_artist`, with the library keys they matched
  - **release groups** credited to a kept artist → `stage_album`
  - **releases** credited to a kept artist: only the **library's songs** (a
    track's own credit first, else the release's; artist key and title key
    must be a file of the library) → `stage_song`, where the earliest year
    and its album win (year from the release group's first release date).
    `cover_release` is the first release with a front cover per album.
    Without that filter, the release pass would keep every track of every
    kept artist.
- [x] **Swap in** once the three passes succeeded, in one transaction (a
      failed import keeps the old data): the old `source = dump` rows are
      deleted, then the staged rows are inserted where no row exists, so API
      rows win. API albums get the dump's `cover_release_mbid`
- [x] **Then every file is matched locally** (no request), skipping files
      chosen by hand:
  - artist by key, else by alias; among namesakes, the one with the song,
    else the one with most albums
  - song by title key, the earliest year
  - album by title, else the song's
  - confidence as in phase 2 (`pick::confidence`)
  - the API is left for what the dump didn't have, and for covers
- [x] `POST /api/musicbrainz/import` (202; 409 while one runs; 503 without
      MusicBrainz or the index); Settings: "Import the MusicBrainz dump"
      (confirmed first, since it takes about an hour and 27 GB). Progress
      is in `/api/musicbrainz/status`'s `import` part (pass, MB received and
      total, GB decoded and total, lines, rows kept, outcome or error), **polled**
      every 2 s like the crawler instead of SSE. The newest `LATEST` is checked
      at most hourly, and "A newer dump is out" is shown when it differs from
      the imported one
- [x] Downloads use a client with no overall timeout (connect 30 s, read
      120 s)
- [x] Tests: a fake `data.metabrainz.org` (LATEST, SHA256SUMS, range
      requests, cut downloads) runs a full import and local match, a checksum
      mismatch then a resume at that pass, a cut download that restarts its
      pass, refused big blocks (nothing downloaded), and one import at a time
- [x] **Benchmark** (2026-12-05, dump `20261202-001001`, release build, one
      decoding thread, the 251-file `test/` library):

| Pass          | Time   | Compressed | Download   | Decoded  | Decoding  |
| ------------- | ------ | ---------- | ---------- | -------- | --------- |
| artist        | ~3.7 m | 1.76 GB    | ~8 MB/s    | 18.0 GB  | ~80 MB/s  |
| release-group | ~3.5 m | 1.32 GB    | ~6 MB/s    | 19.0 GB  | ~90 MB/s  |
| release       | ~60 m  | 24.2 GB    | ~6.7 MB/s  | 373.5 GB | ~104 MB/s |
| **total**     | 67 min | 27.3 GB    | (decoding) | 410 GB   |           |

The download follows decoding speed (the channels push back). Peak RSS was
226 MB (12 MB idle). The result: 39 artists, 2,667 albums and 460 songs
kept from ~6M releases, and `musicbrainz.db` at 2.5 MB; 10 files matched
(most of `test/` has no artist metadata). Time grows with the dump, not
with the library; rows kept grow with the library.

### 5. Search ✅

Choices (2026-12-05): suggestions offer the files' own spellings (found
through MusicBrainz names too), groups take the MusicBrainz names, the genre
is the song's else the album's else the artist's, and **unsure matches count
as none** (confidence < 60 unless chosen by hand: `data::sure_match_sql`).

- [x] Every search connection attaches `musicbrainz.db` as `mb`
      (`search::attach_musicbrainz`; empty in-memory tables when MusicBrainz is
      off or can't be attached), so there is one SQL path. Migration 5 adds
      indexes on `file_match(artist_mbid)` and `file_match(album_mbid)`
- [x] **Free text**: each word is found in the file's own text (FTS prefix),
      or starts a word of its matched artist's name or album's title
      (`fold_words`: "AC/DC" is "ac dc"), or is a whole artist or alias key
      ("acdc", "gnr"). Words that no MusicBrainz name has stay on the plain
      FTS query. Otherwise files found by their own text rank first (bm25),
      then those found by a name. The ranking is materialized (as a subquery
      it re-ran the FTS query per file: 56 s → 0.17 s for 27k hits at 100k
      files), and snippets are computed for the page only
- [x] Artist / album text (`artist_contains`, `album_contains`) also matches
      the matched artist's name or alias key, or the album's title
- [x] **Suggestions**: the files' artist (album) values with the text, plus
      those whose matched artist's name or alias (album's title) has it,
      after the ones starting with it ("ac/d" offers "ACDC")
- [x] **Filters** `genre=`, `artist_type=`, `country=` on `/api/search`;
      `/api/search/facets` gains `genres`, `artist_types`, `countries` (files
      under the root with a sure match). Settings-free: the three selects show
      once a list has values; countries by name with their flag (MusicBrainz's
      XW Worldwide, XE Europe named)
- [x] **Grouping**: artist and album by the matched names when there are
      some (else the file's), year by the song's first release year only
      ("Unknown year" without a sure match; `files.year` no longer groups and
      is kept for matching later). The page's group keys come from the same
      SQL as the counts
- [x] Hits, favorites and licks carry `year`, `length_ms`, `mb_artist`,
      `mb_album` (`data::match_details`); a hit's line reads
      "Queen · Innuendo · 1991 · 3:55". The Favorites page groups with them
      as the search does
- [x] Tests: store tests on an attached in-memory `mb` (names, aliases,
      unsure, chosen by hand, facets, filters, suggestions); an API test on a
      real migrated `musicbrainz.db`; vitest for grouping, the query string,
      country options. Live check on the dump-imported test library: GB
      filter, year groups, "acdc" under "AC/DC", "Beatles" under "The Beatles",
      Favorites by year
- Measured at 100k files and 90k matches (synthetic worst case, release build):

| Query                                    | Time         |
| ---------------------------------------- | ------------ |
| text that no MusicBrainz name has        | 19 ms        |
| a word in names and texts (27k hits)     | 174 ms       |
| two such words                           | 392 ms       |
| an alias key                             | 47 ms        |
| group by artist / year, no filter (100k) | 207 / 291 ms |
| genre filter (90k hits)                  | 350 ms       |
| artist suggestion found by a name        | 140 ms       |
| facets (5 lists)                         | 600 ms       |

Each typed word costs a scan of the MusicBrainz names (~19 ms for 8k
artists and 20k albums), whether it matches or not. If it shows, cache the
folded names

### 6. Corrections ✅

Choices (2026-12-05): candidates from the database first, MusicBrainz on
demand; one choice is a song (its artist and album with it), the album
adjustable; a choice applies to every file with the same artist and title;
the unsure matches get a Library page of their own.

- [x] `GET /api/musicbrainz/candidates?path=&artist=&title=&album=` (the
      file's metadata) `&search_artist=&search_title=` (what to look for
      instead) `&remote=true` ([`correct.rs`](../web_server/src/service/musicbrainz/correct.rs)):
  - the database's songs with the title's key, any artist (migration 6:
    `mb_song(title_key)`), rated as the crawler would: the file's artist
    (name or alias) 90, another 55; the file's album ±
  - with `remote`, MusicBrainz's recording search through the crawler's
    client and throttle: recordings of one artist with one title are one
    song (`pick::song_candidates`, the year and album chosen as
    `pick_song` does, which now shares `pick_group`), with the albums its
    releases are on; the songs are kept (`source = api`) so a choice finds
    them
  - one row per song as shown: a recording known and searched is one, and
    rows that look the same (same artist, same title once folded, same album)
    are one;
    the current match first. Songs whose artist isn't known here (kept from
    a search) are left out of the database's list
  - the namesake artists (by key or alias) with their album count, for
    "artist only"; how many other files a choice applies to
- [x] `GET /api/musicbrainz/albums?artist=`: the artist's known albums
      (studio albums first), after the song's own in the album list
- [x] `POST /api/musicbrainz/choose { file, choice }`: `song` (with an
      album, else its own), `artist`, `none` (not on MusicBrainz: an empty
      match chosen by hand, never looked up again; the popover says "Not on
      MusicBrainz (said by hand)", state `nomatch`) or `confirm`. The
      artist's and album's details are fetched first when unknown (503 when
      MusicBrainz can't be reached, nothing written). Written `chosen_by =
      user`, confidence 100, the files' jobs dropped
- [x] **Scope**: the file and every indexed file under the root with the
      same artist and title keys, except those chosen by hand otherwise.
      One chosen by hand like the file (set with it) moves with it, so
      correcting again keeps the group together. 403 outside the root
- [x] `GET /api/musicbrainz/unsure?offset=&limit=`: automatic matches below
      60 under the root, least sure first, with the files' own metadata
      (index) and covers
- [x] Score popover: "Not this? Pick the right song…" (or "Find it on
      MusicBrainz…" when nothing was found or after "not on MusicBrainz"):
      the score details carry the file (`file: { path, artist, title, album }`)
- [x] The picker: the file's line, artist and title fields with "Search
      MusicBrainz" (after 5 s it says MusicBrainz is busy and asked again;
      a failed search keeps the list shown), the songs (title, artist,
      album, year, length, confidence, "(now)"), the album select, "Only
      the artist" (namesakes with type, flag, area, albums), the scope
      line, "Not on MusicBrainz", "Use this song"
- [x] Library › Review (shown while some are unsure, with their count):
      rows with the cover, the file, what it was matched to and how sure,
      Confirm / Not this… / No match, 50 at a time. Settings shows "N unsure
      matches to review ›", which opens it
- [x] Tests: `song_candidates` on the saved Queen search, ranking and
      merging, API tests against the fake MusicBrainz (local and searched
      candidates, a song on another album for two files, none, artist,
      refusals, review and confirm), vitest for the picker's helpers. Live
      check: Review on a lowered match, Confirm, the popover's picker on
      Queen ("2 other files"), none then the song again, a real MusicBrainz
      search (1 s; another time 503 six times, said after 7 s)

## Dependencies to add

- Added in phase 2: `reqwest` (`rustls-no-provider`, `gzip`, `query`),
  `rustls` (`ring`). New license in the tree: `webpki-root-certs`
  (CDLA-Permissive-2.0, Mozilla's root certificates, via reqwest's verifier),
  not on `deny.toml`'s allow list
- Added in phase 4: `lzma-rs` (0.3, MIT), `tar` (0.4, MIT/Apache-2.0, no
  `xattr`), `sha2` (0.11, already in the tree), `futures-util` (no default
  features, already in the tree); reqwest gains `stream`. `cargo audit` is
  clean. Licenses were checked by hand, because `cargo deny` still stops on
  `deny.toml`'s obsolete `unlicensed` and `notice` keys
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
