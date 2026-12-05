# MusicBrainz metadata — Roadmap

Goal: richer metadata for a library of 170k+ scores — a small cover for the
open score, artist details (links, country, type, genres), album and song
details (year, length, genres), and a better search (canonical names, genres,
years) — from MusicBrainz, through its API and its JSON dumps.

Status: plan (2026-12-05). Nothing implemented yet.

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

### 1. Foundations

- `musicbrainz.db`: tables above, schema version, opened beside `library.db`
  (`--musicbrainz <path>`, `musicbrainz = false` in `score_server.toml`)
- Keys and the decoration stripping (pure functions, unit tested on real tab
  titles)
- `GET /api/musicbrainz/status`: counts (artists, albums, songs, files
  matched, unsure, queue length, last dump), shown in Settings

### 2. API crawler

- Client: `reqwest` (rustls: no OpenSSL, simpler for Nix and Windows), the
  User-Agent above, **one request per second at most** for all callers
  together, backing off on 503 and honoring `Retry-After`, a timeout per
  request
- Per file, with the cache asked first (`lookup`, then the `mb_*` tables):
  - song: recording search `recording:"<title>" AND artist:"<artist>"` →
    recording, artist, releases with their release groups and dates
  - artist (once per artist): lookup `inc=url-rels+genres+aliases`
  - album (once per album): release-group lookup `inc=genres+url-rels`
  - song genres: recording lookup `inc=genres` (one more request per song)
- Song genres: genres only (`inc=genres`), tags ignored
- Queue priorities: **score opened** (when neither `file_match` nor `lookup`
  has it; the page is told when its match and cover are ready) > **favorite
  added** > **search page** (only the files of the page shown, unmatched ones)
  > **manual run** (the whole library, favorites first, then by artist so each
  > artist is looked up once)
- `POST /api/musicbrainz/crawl` (start / stop the manual run), progress as
  SSE like indexing; the queue resumes after a restart
- Cost: about 2 requests per distinct artist, 1 per distinct album, 1–2 per
  distinct song. To size it for this library:
  `SELECT count(DISTINCT artist), count(DISTINCT artist || '|' || album), count(DISTINCT artist || '|' || title) FROM files;`
  (e.g. 30k artists + 40k albums + 120k songs ≈ 340k requests ≈ 4 days at
  1/s: the reason for phase 4)

### 3. Covers and score details in the UI

- Cover Art Archive: `release-group/<mbid>/front-250`, falling back to
  `release/<cover_release_mbid>/front-250`; its own throttle (it isn't the
  MusicBrainz API); "no cover" remembered
- `GET /api/musicbrainz/cover/<album_mbid>`: from the cache folder, fetched on
  first ask
- `/api/score/{id}/info` (and search hits, favorites, licks) carry the match:
  artist (type, country, genres, links), album (year, type, genres, links),
  song (year, length, genres), confidence
- Score bar: small cover beside the title; a popover with the artist (type,
  country flag, genres, links as icons: Wikidata, Discogs, homepage…), the
  album and the song
- Search and Favorites rows: a small cover thumbnail (lazy loaded)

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

- `reqwest` (rustls), `lzma-rs`, `tar`, `sha2` — none in the tree today;
  licenses to check with `cargo deny` (fix `deny.toml`'s obsolete `unlicensed`
  key first)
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
