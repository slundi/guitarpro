/* @ts-self-types="./renderer_wasm.d.ts" */

/**
 * A laid-out score: its systems' SVGs, written when asked for, and where
 * everything is. In pixels.
 */
export class Drawing {
    static __wrap(ptr) {
        const obj = Object.create(Drawing.prototype);
        obj.__wbg_ptr = ptr;
        DrawingFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        DrawingFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_drawing_free(ptr, 0);
    }
    /**
     * The glyphs the systems use: an SVG for the document to hold once.
     * @param {Font} font
     * @returns {string}
     */
    glyphsSvg(font) {
        let deferred2_0;
        let deferred2_1;
        try {
            _assertClass(font, Font);
            const ret = wasm.drawing_glyphsSvg(this.__wbg_ptr, font.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * @returns {number}
     */
    get height() {
        const ret = wasm.drawing_height(this.__wbg_ptr);
        return ret;
    }
    /**
     * Where the systems, bars and notes are, as JSON: an array of
     * `SystemPlaces`.
     * @param {Font} font
     * @returns {string}
     */
    places(font) {
        let deferred2_0;
        let deferred2_1;
        try {
            _assertClass(font, Font);
            const ret = wasm.drawing_places(this.__wbg_ptr, font.__wbg_ptr);
            var ptr1 = ret[0];
            var len1 = ret[1];
            if (ret[3]) {
                ptr1 = 0; len1 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred2_0 = ptr1;
            deferred2_1 = len1;
            return getStringFromWasm0(ptr1, len1);
        } finally {
            wasm.__wbindgen_free(deferred2_0, deferred2_1, 1);
        }
    }
    /**
     * A system's SVG, by index; empty when there is no such system.
     * @param {number} index
     * @param {Font} font
     * @returns {string}
     */
    systemSvg(index, font) {
        let deferred1_0;
        let deferred1_1;
        try {
            _assertClass(font, Font);
            const ret = wasm.drawing_systemSvg(this.__wbg_ptr, index, font.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * @returns {number}
     */
    get width() {
        const ret = wasm.drawing_width(this.__wbg_ptr);
        return ret;
    }
}
if (Symbol.dispose) Drawing.prototype[Symbol.dispose] = Drawing.prototype.free;

/**
 * A SMuFL music font.
 */
export class Font {
    static __wrap(ptr) {
        const obj = Object.create(Font.prototype);
        obj.__wbg_ptr = ptr;
        FontFinalization.register(obj, obj.__wbg_ptr, obj);
        return obj;
    }
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        FontFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_font_free(ptr, 0);
    }
    /**
     * Bravura, embedded in the module.
     * @returns {Font}
     */
    static bravura() {
        const ret = wasm.font_bravura();
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return Font.__wrap(ret[0]);
    }
    /**
     * A font from its OTF/TTF bytes and its SMuFL metadata JSON.
     * @param {Uint8Array | number[]} font
     * @param {string} metadata_json
     * @returns {Font}
     */
    static fromBytes(font, metadata_json) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passArray8ToWasm0(font, wasm.__wbindgen_malloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = passStringToWasm0(metadata_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.font_fromBytes(ptr0, len0, ptr1, len1);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return Font.__wrap(ret[0]);
    }
    /**
     * The glyph's box in staff spaces, y up: `[swX, swY, neX, neY]`.
     * @param {string} name
     * @returns {Float32Array | undefined}
     */
    glyphBBox(name) {
        const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.font_glyphBBox(this.__wbg_ptr, ptr0, len0);
        let v2;
        if (ret[0] !== 0) {
            v2 = getArrayF32FromWasm0(ret[0], ret[1]).slice();
            wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        }
        return v2;
    }
    /**
     * Whether the font draws the glyph with this SMuFL name.
     * @param {string} name
     * @returns {boolean}
     */
    hasGlyph(name) {
        const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.font_hasGlyph(this.__wbg_ptr, ptr0, len0);
        return ret !== 0;
    }
    /**
     * The font's name, from its metadata.
     * @returns {string}
     */
    get name() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.font_name(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Draws a score file with `settings`: an array of SVG documents, one
     * per page (one in a continuous layout).
     * @param {Uint8Array | number[]} file
     * @param {RenderSettings} settings
     * @returns {string[]}
     */
    renderSvgWith(file, settings) {
        _assertClass(settings, RenderSettings);
        const ptr0 = passArray8ToWasm0(file, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.font_renderSvgWith(this.__wbg_ptr, ptr0, len0, settings.__wbg_ptr);
        if (ret[3]) {
            throw takeFromExternrefTable0(ret[2]);
        }
        var v2 = getArrayJsValueFromWasm0(ret[0], ret[1]);
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v2;
    }
    /**
     * Draws a track of a score file (.gp3/.gp4/.gp5/.gpx/.gp/.mscz, told
     * by its content) as one SVG document: the staves the file gives,
     * `barsPerLine` bars on each line, 8 px a staff space.
     * @param {Uint8Array | number[]} file
     * @param {number} track
     * @param {number} bars_per_line
     * @returns {string}
     */
    renderSvg(file, track, bars_per_line) {
        let deferred5_0;
        let deferred5_1;
        try {
            const val2 = +track;
            const val3 = +bars_per_line;
            const ptr0 = passArray8ToWasm0(file, wasm.__wbindgen_malloc);
            const len0 = WASM_VECTOR_LEN;
            const ret = wasm.font_renderSvg(this.__wbg_ptr, ptr0, len0, val2, val3);
            var ptr4 = ret[0];
            var len4 = ret[1];
            if (ret[3]) {
                ptr4 = 0; len4 = 0;
                throw takeFromExternrefTable0(ret[2]);
            }
            deferred5_0 = ptr4;
            deferred5_1 = len4;
            return getStringFromWasm0(ptr4, len4);
        } finally {
            wasm.__wbindgen_free(deferred5_0, deferred5_1, 1);
        }
    }
}
if (Symbol.dispose) Font.prototype[Symbol.dispose] = Font.prototype.free;

/**
 * What [`Font::render_svg_with`] draws: the tracks, the bars, the layout,
 * the staves and the tab's look, and the system and page breaks. Starts as
 * the defaults: the first track, A4 pages (or the file's), lines broken
 * by width, the staves the file gives, rhythm on the tab only without the
 * standard staff, stems below it, its lines 1.5 staff spaces apart.
 */
export class RenderSettings {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        RenderSettingsFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_rendersettings_free(ptr, 0);
    }
    /**
     * A `.msorlayout` file of the layout file's hints and the breaks set
     * here.
     * @returns {Uint8Array}
     */
    layoutFileBytes() {
        const ret = wasm.rendersettings_layoutFileBytes(this.__wbg_ptr);
        if (ret[3]) {
            throw takeFromExternrefTable0(ret[2]);
        }
        var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        return v1;
    }
    constructor() {
        const ret = wasm.rendersettings_new();
        this.__wbg_ptr = ret;
        RenderSettingsFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * A fixed number of bars on each line (at least 1); none: as many as
     * fit (or every bar on one line in a continuous layout without a
     * width).
     * @param {number | null} [bars]
     */
    setBarsPerLine(bars) {
        wasm.rendersettings_setBarsPerLine(this.__wbg_ptr, isLikeNone(bars) ? 0xFFFFFF : bars);
    }
    /**
     * The first bar drawn (0-based), and how many (none: to the end).
     * @param {number} first
     * @param {number | null} [count]
     */
    setBars(first, count) {
        wasm.rendersettings_setBars(this.__wbg_ptr, first, isLikeNone(count) ? 0xFFFFFF : count);
    }
    /**
     * Chords to show instead of the file's, as JSON: an array of
     * `{track, bar, onset, name, frets?, first_fret?}` (`renderer::ChordMark`).
     * What is shown of them is [`Self::set_chords`]'s.
     * @param {string} json
     */
    setChordMarks(json) {
        const ptr0 = passStringToWasm0(json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setChordMarks(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * `off`, `names` or `diagrams` (with their names).
     * @param {string} what
     */
    setChords(what) {
        const ptr0 = passStringToWasm0(what, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setChords(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Draws bars that repeat the ones before as measure-repeat signs
     * (the file's own signs are drawn either way).
     * @param {boolean} detect
     */
    setDetectRepeats(detect) {
        wasm.rendersettings_setDetectRepeats(this.__wbg_ptr, detect);
    }
    /**
     * Colors notes by finger: `colors` is four `#rrggbb` separated by
     * commas (index to pinky); `marks`, the page's fingers as JSON
     * (`renderer::FingerMark`), without which they are the file's and
     * the analysis's.
     * @param {string} colors
     * @param {string | null} [marks]
     */
    setFingering(colors, marks) {
        let ptr0, len0, ptr1, len1;
        try {
            ptr0 = passStringToWasm0(colors, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = isLikeNone(marks) ? 0 : passStringToWasm0(marks, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.rendersettings_setFingering(this.__wbg_ptr, ptr0, len0, ptr1, len1);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Whether the tab's hammer-ons and pull-offs have an "H" or "P".
     * @param {boolean} shown
     */
    setHammerLetters(shown) {
        wasm.rendersettings_setHammerLetters(this.__wbg_ptr, shown);
    }
    /**
     * A `.msorlayout` file's bytes (its system and page breaks); none to
     * forget it.
     * @param {Uint8Array | number[] | null} [bytes]
     */
    setLayoutFile(bytes) {
        var ptr0 = isLikeNone(bytes) ? 0 : passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        var len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setLayoutFile(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * `pages` or `continuous`.
     * @param {string} layout
     */
    setLayout(layout) {
        const ptr0 = passStringToWasm0(layout, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setLayout(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * New pages at these bars (0-based), with the layout file's.
     * @param {Uint16Array | number[]} bars
     */
    setPageBreaks(bars) {
        const ptr0 = passArray16ToWasm0(bars, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.rendersettings_setPageBreaks(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * `a4`, `letter` or `WIDTHxHEIGHT` in millimetres; none: the file's,
     * else A4.
     * @param {string | null} [size]
     */
    setPageSize(size) {
        var ptr0 = isLikeNone(size) ? 0 : passStringToWasm0(size, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        var len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setPageSize(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Pixels per staff space (continuous layout).
     * @param {number} pixels
     */
    setScale(pixels) {
        const ret = wasm.rendersettings_setScale(this.__wbg_ptr, pixels);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Shows the scales' names; `diagrams` is "off", "once" or "changes",
     * `outside` the `#rrggbb` of the notes outside them; `marks`, the
     * page's scales as JSON (`renderer::ScaleMark`), without which they
     * are detected.
     * @param {string} diagrams
     * @param {string | null} [outside]
     * @param {string | null} [marks]
     */
    setScales(diagrams, outside, marks) {
        let ptr0, len0, ptr1, len1, ptr2, len2;
        try {
            ptr0 = passStringToWasm0(diagrams, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len0 = WASM_VECTOR_LEN;
            ptr1 = isLikeNone(outside) ? 0 : passStringToWasm0(outside, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len1 = WASM_VECTOR_LEN;
            ptr2 = isLikeNone(marks) ? 0 : passStringToWasm0(marks, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
            len2 = WASM_VECTOR_LEN;
        } catch (e) {
            if (ptr2) { wasm.__wbindgen_free(ptr2, len2 * 1, 1); }
            if (ptr1) { wasm.__wbindgen_free(ptr1, len1 * 1, 1); }
            if (ptr0) { wasm.__wbindgen_free(ptr0, len0 * 1, 1); }
            throw e;
        }
        const ret = wasm.rendersettings_setScales(this.__wbg_ptr, ptr0, len0, ptr1, len1, ptr2, len2);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Millimetres per staff space on pages; none: the file's, else 1.75.
     * @param {number | null} [millimetres]
     */
    setStaffSpaceMm(millimetres) {
        const ret = wasm.rendersettings_setStaffSpaceMm(this.__wbg_ptr, isLikeNone(millimetres) ? Number.MAX_SAFE_INTEGER : Math.fround(millimetres));
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * `file`, `score`, `tab` or `both`.
     * @param {string} staves
     */
    setStaves(staves) {
        const ptr0 = passStringToWasm0(staves, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setStaves(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * New lines at these bars (0-based), with the layout file's.
     * @param {Uint16Array | number[]} bars
     */
    setSystemBreaks(bars) {
        const ptr0 = passArray16ToWasm0(bars, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.rendersettings_setSystemBreaks(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * The distance between the tab's lines, in staff spaces (1 to 3).
     * @param {number} spaces
     */
    setTabLineSpacing(spaces) {
        const ret = wasm.rendersettings_setTabLineSpacing(this.__wbg_ptr, spaces);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * `auto`, `always` or `never`.
     * @param {string} when
     */
    setTabRhythm(when) {
        const ptr0 = passStringToWasm0(when, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setTabRhythm(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * `below`, `through` or `above`.
     * @param {string} place
     */
    setTabStems(place) {
        const ptr0 = passStringToWasm0(place, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.rendersettings_setTabStems(this.__wbg_ptr, ptr0, len0);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * One track, by 0-based index.
     * @param {number} track
     */
    setTrack(track) {
        wasm.rendersettings_setTrack(this.__wbg_ptr, track);
    }
    /**
     * The tracks, by 0-based index, from the top of each system.
     * @param {Uint32Array | number[]} tracks
     */
    setTracks(tracks) {
        const ptr0 = passArray32ToWasm0(tracks, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        wasm.rendersettings_setTracks(this.__wbg_ptr, ptr0, len0);
    }
    /**
     * The continuous layout's width in pixels, its lines wrapped to it;
     * none: every bar on one line.
     * @param {number | null} [pixels]
     */
    setWidth(pixels) {
        const ret = wasm.rendersettings_setWidth(this.__wbg_ptr, isLikeNone(pixels) ? Number.MAX_SAFE_INTEGER : Math.fround(pixels));
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
}
if (Symbol.dispose) RenderSettings.prototype[Symbol.dispose] = RenderSettings.prototype.free;

/**
 * A score file read once, to draw again and again (other tracks, sizes…).
 */
export class Score {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        ScoreFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_score_free(ptr, 0);
    }
    /**
     * Lays the score out for a screen with `settings` (a continuous
     * layout, whatever they say), to show system by system.
     * @param {Font} font
     * @param {RenderSettings} settings
     * @returns {Drawing}
     */
    draw(font, settings) {
        _assertClass(font, Font);
        _assertClass(settings, RenderSettings);
        const ret = wasm.score_draw(this.__wbg_ptr, font.__wbg_ptr, settings.__wbg_ptr);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        return Drawing.__wrap(ret[0]);
    }
    /**
     * A .gp3/.gp4/.gp5/.gpx/.gp/.mscz file, told by its content.
     * @param {Uint8Array | number[]} file
     */
    constructor(file) {
        const ptr0 = passArray8ToWasm0(file, wasm.__wbindgen_malloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.score_new(ptr0, len0);
        if (ret[2]) {
            throw takeFromExternrefTable0(ret[1]);
        }
        this.__wbg_ptr = ret[0];
        ScoreFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * @returns {number}
     */
    get trackCount() {
        const ret = wasm.score_trackCount(this.__wbg_ptr);
        return ret >>> 0;
    }
}
if (Symbol.dispose) Score.prototype[Symbol.dispose] = Score.prototype.free;

/**
 * The codepoint of the glyph with this SMuFL name.
 * @param {string} name
 * @returns {number | undefined}
 */
export function glyphCodepoint(name) {
    const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
    const len0 = WASM_VECTOR_LEN;
    const ret = wasm.glyphCodepoint(ptr0, len0);
    return ret === Number.MAX_SAFE_INTEGER ? undefined : ret;
}

/**
 * The renderer's version.
 * @returns {string}
 */
export function rendererVersion() {
    let deferred1_0;
    let deferred1_1;
    try {
        const ret = wasm.rendererVersion();
        deferred1_0 = ret[0];
        deferred1_1 = ret[1];
        return getStringFromWasm0(ret[0], ret[1]);
    } finally {
        wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
    }
}
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg_Error_562e9416b3d784fb: function(arg0, arg1) {
            const ret = Error(getStringFromWasm0(arg0, arg1));
            return ret;
        },
        __wbg___wbindgen_throw_a69a1cfc42edeaa0: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbindgen_generic_0000000000000001: function(arg0, arg1) {
            // Cast intrinsic for `Ref(String) -> Externref`.
            const ret = getStringFromWasm0(arg0, arg1);
            return ret;
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            table.set(0, undefined);
            table.set(1024, undefined);
            table.set(1025, null);
            table.set(1026, true);
            table.set(1027, false);
        },
    };
    return {
        __proto__: null,
        "./renderer_wasm_bg.js": import0,
    };
}

const DrawingFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_drawing_free(ptr, 1));
const FontFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_font_free(ptr, 1));
const RenderSettingsFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_rendersettings_free(ptr, 1));
const ScoreFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_score_free(ptr, 1));

function _assertClass(instance, klass) {
    if (!(instance instanceof klass)) {
        throw new Error(`expected instance of ${klass.name}`);
    }
}

function getArrayF32FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getFloat32ArrayMemory0().subarray(ptr / 4, ptr / 4 + len);
}

function getArrayJsValueFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    const mem = getDataViewMemory0();
    const result = [];
    for (let i = ptr; i < ptr + 4 * len; i += 4) {
        result.push(wasm.__wbindgen_externrefs.get(mem.getUint32(i, true)));
    }
    wasm.__externref_drop_slice(ptr, len);
    return result;
}

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

let cachedDataViewMemory0 = null;
function getDataViewMemory0() {
    if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
        cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
    }
    return cachedDataViewMemory0;
}

let cachedFloat32ArrayMemory0 = null;
function getFloat32ArrayMemory0() {
    if (cachedFloat32ArrayMemory0 === null || cachedFloat32ArrayMemory0.byteLength === 0) {
        cachedFloat32ArrayMemory0 = new Float32Array(wasm.memory.buffer);
    }
    return cachedFloat32ArrayMemory0;
}

function getStringFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return decodeText(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

let cachedUint16ArrayMemory0 = null;
function getUint16ArrayMemory0() {
    if (cachedUint16ArrayMemory0 === null || cachedUint16ArrayMemory0.byteLength === 0) {
        cachedUint16ArrayMemory0 = new Uint16Array(wasm.memory.buffer);
    }
    return cachedUint16ArrayMemory0;
}

let cachedUint32ArrayMemory0 = null;
function getUint32ArrayMemory0() {
    if (cachedUint32ArrayMemory0 === null || cachedUint32ArrayMemory0.byteLength === 0) {
        cachedUint32ArrayMemory0 = new Uint32Array(wasm.memory.buffer);
    }
    return cachedUint32ArrayMemory0;
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

function isLikeNone(x) {
    return x === undefined || x === null;
}

function passArray16ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 2, 2) >>> 0;
    getUint16ArrayMemory0().set(arg, ptr / 2);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArray32ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 4, 4) >>> 0;
    getUint32ArrayMemory0().set(arg, ptr / 4);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passArray8ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 1, 1) >>> 0;
    getUint8ArrayMemory0().set(arg, ptr / 1);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeFromExternrefTable0(idx) {
    const value = wasm.__wbindgen_externrefs.get(idx);
    wasm.__externref_table_dealloc(idx);
    return value;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(bytes) {
    numBytesDecoded += bytes.length;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
        cachedTextDecoder.decode();
        numBytesDecoded = bytes.length;
    }
    return cachedTextDecoder.decode(bytes);
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedDataViewMemory0 = null;
    cachedFloat32ArrayMemory0 = null;
    cachedUint16ArrayMemory0 = null;
    cachedUint32ArrayMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (!module.ok) {
            throw new Error(`failed to fetch Wasm: ${module.status} ${module.statusText} fetching '${module.url}'`);
        }

        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

let __wbg_init_promise;
async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;
    if (__wbg_init_promise === undefined) {
        __wbg_init_promise = __wbg_init_once(module_or_path);
        __wbg_init_promise.catch(() => { __wbg_init_promise = undefined; });
    }
    return __wbg_init_promise;
}

async function __wbg_init_once(module_or_path) {

    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('renderer_wasm_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
