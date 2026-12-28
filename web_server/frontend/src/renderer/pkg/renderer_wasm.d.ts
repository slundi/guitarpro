/* tslint:disable */
/* eslint-disable */

/**
 * A laid-out score: its systems' SVGs, written when asked for, and where
 * everything is. In pixels.
 */
export class Drawing {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * The glyphs the systems use: an SVG for the document to hold once.
     */
    glyphsSvg(font: Font): string;
    /**
     * Where the systems, bars and notes are, as JSON: an array of
     * `SystemPlaces`.
     */
    places(font: Font): string;
    /**
     * A system's SVG, by index; empty when there is no such system.
     */
    systemSvg(index: number, font: Font): string;
    readonly height: number;
    readonly width: number;
}

/**
 * A SMuFL music font.
 */
export class Font {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Bravura, embedded in the module.
     */
    static bravura(): Font;
    /**
     * A font from its OTF/TTF bytes and its SMuFL metadata JSON.
     */
    static fromBytes(font: Uint8Array | number[], metadata_json: string): Font;
    /**
     * The glyph's box in staff spaces, y up: `[swX, swY, neX, neY]`.
     */
    glyphBBox(name: string): Float32Array | undefined;
    /**
     * Whether the font draws the glyph with this SMuFL name.
     */
    hasGlyph(name: string): boolean;
    /**
     * Draws a score file with `settings`: an array of SVG documents, one
     * per page (one in a continuous layout).
     */
    renderSvgWith(file: Uint8Array | number[], settings: RenderSettings): string[];
    /**
     * Draws a track of a score file (.gp3/.gp4/.gp5/.gpx/.gp/.mscz, told
     * by its content) as one SVG document: the staves the file gives,
     * `barsPerLine` bars on each line, 8 px a staff space.
     */
    renderSvg(file: Uint8Array | number[], track: number, bars_per_line: number): string;
    /**
     * The font's name, from its metadata.
     */
    readonly name: string;
}

/**
 * What [`Font::render_svg_with`] draws: the tracks, the bars, the layout,
 * the staves and the tab's look, and the system and page breaks. Starts as
 * the defaults: the first track, A4 pages (or the file's), lines broken
 * by width, the staves the file gives, rhythm on the tab only without the
 * standard staff, stems below it, its lines 1.5 staff spaces apart.
 */
export class RenderSettings {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * A `.msorlayout` file of the layout file's hints and the breaks set
     * here.
     */
    layoutFileBytes(): Uint8Array;
    constructor();
    /**
     * A fixed number of bars on each line (at least 1); none: as many as
     * fit (or every bar on one line in a continuous layout without a
     * width).
     */
    setBarsPerLine(bars?: number | null): void;
    /**
     * The first bar drawn (0-based), and how many (none: to the end).
     */
    setBars(first: number, count?: number | null): void;
    /**
     * Chords to show instead of the file's, as JSON: an array of
     * `{track, bar, onset, name, frets?, first_fret?}` (`renderer::ChordMark`).
     * What is shown of them is [`Self::set_chords`]'s.
     */
    setChordMarks(json: string): void;
    /**
     * `off`, `names` or `diagrams` (with their names).
     */
    setChords(what: string): void;
    /**
     * Draws bars that repeat the ones before as measure-repeat signs
     * (the file's own signs are drawn either way).
     */
    setDetectRepeats(detect: boolean): void;
    /**
     * Colors notes by finger: `colors` is four `#rrggbb` separated by
     * commas (index to pinky); `marks`, the page's fingers as JSON
     * (`renderer::FingerMark`), without which they are the file's and
     * the analysis's.
     */
    setFingering(colors: string, marks?: string | null): void;
    /**
     * Whether the tab's hammer-ons and pull-offs have an "H" or "P".
     */
    setHammerLetters(shown: boolean): void;
    /**
     * A `.msorlayout` file's bytes (its system and page breaks); none to
     * forget it.
     */
    setLayoutFile(bytes?: Uint8Array | number[] | null): void;
    /**
     * `pages` or `continuous`.
     */
    setLayout(layout: string): void;
    /**
     * New pages at these bars (0-based), with the layout file's.
     */
    setPageBreaks(bars: Uint16Array | number[]): void;
    /**
     * `a4`, `letter` or `WIDTHxHEIGHT` in millimetres; none: the file's,
     * else A4.
     */
    setPageSize(size?: string | null): void;
    /**
     * Pixels per staff space (continuous layout).
     */
    setScale(pixels: number): void;
    /**
     * Shows the scales' names; `diagrams` is "off", "once" or "changes",
     * `outside` the `#rrggbb` of the notes outside them; `marks`, the
     * page's scales as JSON (`renderer::ScaleMark`), without which they
     * are detected.
     */
    setScales(diagrams: string, outside?: string | null, marks?: string | null): void;
    /**
     * Millimetres per staff space on pages; none: the file's, else 1.75.
     */
    setStaffSpaceMm(millimetres?: number | null): void;
    /**
     * `file`, `score`, `tab` or `both`.
     */
    setStaves(staves: string): void;
    /**
     * New lines at these bars (0-based), with the layout file's.
     */
    setSystemBreaks(bars: Uint16Array | number[]): void;
    /**
     * The distance between the tab's lines, in staff spaces (1 to 3).
     */
    setTabLineSpacing(spaces: number): void;
    /**
     * `auto`, `always` or `never`.
     */
    setTabRhythm(when: string): void;
    /**
     * `below`, `through` or `above`.
     */
    setTabStems(place: string): void;
    /**
     * One track, by 0-based index.
     */
    setTrack(track: number): void;
    /**
     * The tracks, by 0-based index, from the top of each system.
     */
    setTracks(tracks: Uint32Array | number[]): void;
    /**
     * The continuous layout's width in pixels, its lines wrapped to it;
     * none: every bar on one line.
     */
    setWidth(pixels?: number | null): void;
}

/**
 * A score file read once, to draw again and again (other tracks, sizes…).
 */
export class Score {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Lays the score out for a screen with `settings` (a continuous
     * layout, whatever they say), to show system by system.
     */
    draw(font: Font, settings: RenderSettings): Drawing;
    /**
     * A .gp3/.gp4/.gp5/.gpx/.gp/.mscz file, told by its content.
     */
    constructor(file: Uint8Array | number[]);
    readonly trackCount: number;
}

/**
 * The codepoint of the glyph with this SMuFL name.
 */
export function glyphCodepoint(name: string): number | undefined;

/**
 * The renderer's version.
 */
export function rendererVersion(): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_drawing_free: (a: number, b: number) => void;
    readonly __wbg_font_free: (a: number, b: number) => void;
    readonly __wbg_rendersettings_free: (a: number, b: number) => void;
    readonly __wbg_score_free: (a: number, b: number) => void;
    readonly drawing_glyphsSvg: (a: number, b: number) => [number, number, number, number];
    readonly drawing_height: (a: number) => number;
    readonly drawing_places: (a: number, b: number) => [number, number, number, number];
    readonly drawing_systemSvg: (a: number, b: number, c: number) => [number, number];
    readonly drawing_width: (a: number) => number;
    readonly font_bravura: () => [number, number, number];
    readonly font_fromBytes: (a: number, b: number, c: number, d: number) => [number, number, number];
    readonly font_glyphBBox: (a: number, b: number, c: number) => [number, number];
    readonly font_hasGlyph: (a: number, b: number, c: number) => number;
    readonly font_name: (a: number) => [number, number];
    readonly font_renderSvg: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly font_renderSvgWith: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly glyphCodepoint: (a: number, b: number) => number;
    readonly rendererVersion: () => [number, number];
    readonly rendersettings_layoutFileBytes: (a: number) => [number, number, number, number];
    readonly rendersettings_new: () => number;
    readonly rendersettings_setBars: (a: number, b: number, c: number) => void;
    readonly rendersettings_setBarsPerLine: (a: number, b: number) => void;
    readonly rendersettings_setChordMarks: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setChords: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setDetectRepeats: (a: number, b: number) => void;
    readonly rendersettings_setFingering: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly rendersettings_setHammerLetters: (a: number, b: number) => void;
    readonly rendersettings_setLayout: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setLayoutFile: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setPageBreaks: (a: number, b: number, c: number) => void;
    readonly rendersettings_setPageSize: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setScale: (a: number, b: number) => [number, number];
    readonly rendersettings_setScales: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly rendersettings_setStaffSpaceMm: (a: number, b: number) => [number, number];
    readonly rendersettings_setStaves: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setSystemBreaks: (a: number, b: number, c: number) => void;
    readonly rendersettings_setTabLineSpacing: (a: number, b: number) => [number, number];
    readonly rendersettings_setTabRhythm: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setTabStems: (a: number, b: number, c: number) => [number, number];
    readonly rendersettings_setTrack: (a: number, b: number) => void;
    readonly rendersettings_setTracks: (a: number, b: number, c: number) => void;
    readonly rendersettings_setWidth: (a: number, b: number) => [number, number];
    readonly score_draw: (a: number, b: number, c: number) => [number, number, number];
    readonly score_new: (a: number, b: number) => [number, number, number];
    readonly score_trackCount: (a: number) => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
