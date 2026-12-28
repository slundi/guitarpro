import type { Direction } from "./editCursor";
import type { Letter } from "./editPitch";
import { EditHistory } from "./editOps";
import { saveNoteEdits } from "./noteSave";
import { askUnsaved } from "./unsavedDialog";
import { isSignKey } from "./editEntry";
import { type EditCommand, initEditor } from "./editorView";
import { maxVoices } from "./noteEdit";
import { abcUrl, lickAbcUrl, lossLabel, lossSummary, pastedFileName, type AbcText } from "./abc";
import * as alphaTab from "@coderline/alphatab";

import {
  type AlbumBrief,
  type ArtistBrief,
  type Candidates,
  type Choice,
  REVIEW_PAGE_SIZE,
  type SongCandidate,
  type UnsurePage,
  type UnsureRow,
  albumChoices,
  albumLabel,
  artistFacts,
  candidatesQuery,
  confidenceLabel,
  reviewCountLabel,
  scopeLabel,
  songFacts,
  unsureFileLine,
  unsureMatchLine,
} from "./correct";
import {
  EMPTY_POSITION_TEXT,
  type BeatLike,
  formatElapsed,
  formatPosition,
  positionOfBeat,
  transportView,
} from "./transport";
import {
  PREF_SCORE_THEME,
  PREF_UI_THEME,
  SCORE_THEMES,
  type ScoreTheme,
  type UiTheme,
  parseScoreTheme,
  parseUiTheme,
  printColorRules,
} from "./theme";
import {
  type BarRange,
  type LoopSelection,
  DEFAULT_SPEED_PCT,
  IDLE_SELECTION,
  SPEED_STEP_PCT,
  beginLoopSelection,
  clampSpeedPct,
  clickVolume,
  effectiveBpm,
  formatBarRange,
  formatBpm,
  formatSpeed,
  loadFlag,
  loopSelectionPrompt,
  coveredBarRange,
  loopTickRange,
  orderedBarRange,
  saveFlag,
  selectLoopBar,
  speedFactor,
} from "./practice";
import { type RampSettings, clampRamp, parseRampSettings, passesToTarget, rampPoint } from "./practiceRamp";
import {
  DEFAULT_STYLE_THRESHOLD_PCT,
  MAX_STYLE_THRESHOLD_PCT,
  MIN_STYLE_THRESHOLD_PCT,
  PREF_HIDE_PERCUSSION,
  PREF_STYLE_THRESHOLD,
  type TrackIcon,
  type TrackInfo,
  clampStyleThreshold,
  fileStyleIcons,
  infoForTrack,
  isEmptyTrack,
  measureAtFraction,
  occupancySegments,
  stripTitle,
  trackIconsWithStyle,
  tracksShownOnOpen,
} from "./tracks";
import {
  type BarEffort,
  type EffortBadge,
  EFFORT_LEVELS,
  barEffortIndex,
  effortBadge,
  effortFilterLabel,
  hitEffortBadges,
  parseEffortLevel,
} from "./effort";
import {
  type BarLyrics,
  LYRICS_NOTICE_HEADER,
  type LyricBar,
  type LyricsFrom,
  loadLyricChoices,
  lyricSourcesFor,
  lyricsFromPairs,
  lyricsFromQuery,
  lyricsNoticeKinds,
  parseLyricsNotice,
  needsNotice,
  projectLyrics,
  projectionSummary,
  type ProjectionStats,
  remapLyricChoices,
  saveLyricChoice,
  showsLyricsControl,
  snapshotLyrics,
  withLyrics,
  writeLyrics,
} from "./lyrics";
import {
  type SearchControls,
  PREF_OPEN_ARTIST,
  artistFilesLabel,
  emptyControls,
  filterArtists,
  findPinned,
  pinLook,
  withPinned,
} from "./artists";
import {
  type ArtistRef,
  type FacetCount,
  type Facets,
  type IndexEvent,
  type IndexStatus,
  type PinnedArtist,
  type SearchHit,
  type SearchRow,
  type SongRow,
  pageRows,
  songSubtitle,
  songVersionsQueryString,
  type SearchResults,
  type SearchState,
  SEARCH_DEBOUNCE_MS,
  debounce,
  facetLabel,
  formatCount,
  formatIndexStatus,
  formatResultCount,
  hitIcons,
  namedNoteMatches,
  type NamedNoteMatch,
  type SearchPassage,
  clampMinBars,
  clampMinRun,
  isBarsPassage,
  isRunSearch,
  hitSubtitle,
  PREF_SEARCH_TUNINGS,
  parseSavedTunings,
  type InstrumentFilter,
  PREF_SEARCH_INSTRUMENT,
  RANGE_HIGHEST,
  RANGE_LOWEST,
  STRING_CHOICES,
  parseSavedInstrument,
  rangeChoiceLabel,
  rangeLabel,
  tempoBounds,
  tempoFilter,
  tempoLabel,
  tuningSummary,
  hitTitle,
  formatInfo,
  lyricsUnread,
  hitTooltip,
  isSearchActive,
  isVersionSort,
  notesProblem,
  parseSearchSort,
  type SearchSort,
  runSummary,
  searchQueryString,
  suggestQueryString,
  snippetSegments,
  latestRequest,
  genreSuggestions,
} from "./search";
import {
  type ActiveTab,
  type BottomTab,
  EMPTY_TABS,
  FAVORITES,
  GEAR,
  LIBRARY,
  PREF_OPEN_TABS,
  type ScoreTab,
  type TabsState,
  type ViewState,
  activate,
  activeScoreTab,
  closeTab,
  findByPath,
  findBySession,
  findTab,
  fromSaved,
  isActive,
  openScoreTab,
  tabLabel,
  toSaved,
  updateTab,
} from "./tabs";
import { attachSuggest } from "./suggest";
import {
  type ChordBar,
  type ChordNote,
  type ChordRules,
  type ChordsMode,
  beatTicks,
  chordDiagram,
  chordDisplayOf,
  defaultChordRules,
  detectBar,
  detectTrack,
  parseChordRules,
  parseChordsMode,
  serializeChordRules,
  showsDiagram,
} from "./chords";
import { type ChordSettingsFields, initChordSettings, readChordRules, showChordRules } from "./chordSettings";
import { type DialogSettings, type SettingsChoices, exportSettings, importSettings, listForToast } from "./settingsFile";
import {
  DEFAULT_KEYMAP,
  type KeyAction,
  type EditorAction,
  type Keymap,
  type KeyEventLike,
  actionFor,
  isEditorAction,
  keymapFromJson,
  keymapToJson,
  rowFor,
  strokeLabel,
} from "./keymap";
import { initKeymapView, keyNames } from "./keymapView";
import {
  type Alternative,
  type AlternativeKind,
  type Alternatives,
  type AlternativesRequest,
  type BeatRewrite,
  type ChordBeats,
  type ChordPick,
  type ChordSpot,
  type BeatAddress,
  type Neighbour,
  alternativesRequest,
  chordAtPoint,
  isPicked,
  rewrittenBeats,
  secondsBetween,
  tuningFromLowest,
  withoutBeats,
  withPick,
} from "./chordAlternatives";
import { ChordRewriter, beatAddress, beatAt } from "./chordRewrite";
import { type BassMode, type BassRemoval, BassRemover, modesDone } from "./bassRemoval";
import { type PopoverState, popoverPlace, renderChordPopover } from "./chordPopover";
import {
  type StaffPitch,
  clampTranspose,
  shapeHint,
  transposeKeySignature,
  transposeLabel,
  transposeStaff,
  transposeTitle,
} from "./transpose";
import { isNotationOnly, isReadOnlyFile } from "./notation";
import {
  type DetailsView,
  type FacetOption,
  type FileRef,
  type FileDetails,
  type MusicBrainzStatus,
  countryFlag,
  countryOptions,
  coverUrl,
  crawlerActive,
  detailsView,
  formatCrawler,
  formatImport,
  formatMusicBrainzStatus,
  lookupPending,
  newerDump,
} from "./musicbrainz";
import {
  type GroupBy,
  PREF_FAVORITES_GROUP,
  PREF_SEARCH_GROUP,
  PREF_SEARCH_SONGS,
  PREF_SEARCH_SORT,
  chunkGroups,
  groupItems,
  parseGroupBy,
} from "./grouping";
import { buildGroupSection, closeMenus, initMenus, initPanelNav, refreshMenuBadges, renderTabStrip, showPage, showPanel } from "./shell";
import {
  type SelectionAction,
  type SelectionActionId,
  type SelectionState,
  barInSelection,
  copyTabBlock,
  exportImageBlock,
  isKeyboardTrack,
  placeAbove,
  placeAtPointer,
  findBarsBlock,
  findPassageBlock,
  practiceBlock,
  removeBassBlock,
  renderSelectionMenu,
  saveLickBlock,
  selectionActions,
} from "./selectionMenu";
import {
  DEFAULT_ASCII_TAB_WIDTH,
  MAX_ASCII_TAB_WIDTH,
  MIN_ASCII_TAB_WIDTH,
  PREF_ASCII_TAB_WIDTH,
  type TabSign,
  asciiTab,
  barSigns,
  capoLine,
  clampAsciiTabWidth,
  lineNames,
  openingLine,
  tabBars,
  tabTitle,
} from "./asciiTab";
import {
  MAX_PASSAGE_EVENTS,
  type PassageBeat,
  type PassageGroup,
  type PassageLink,
  type PassageOption,
  type PassagePositions,
  type PositionsState,
  groupPassage,
  noteRefs,
  optionName,
  optionRewrites,
  passageRequest,
  renderPositionsDialog,
} from "./passagePositions";
import { type ImageOptions, PREF_IMAGE_EXPORT, imageFileName, imageTitle, parseImageOptions } from "./imageExport";
import { type RenderedImage, canCopyImage, copyPng, renderBarsSvg, svgToPng } from "./imageRender";
import {
  type LickFilter,
  type LickKind,
  type LickView,
  defaultLickName,
  filterLicks,
  kindLabel,
  lickFindBlocker,
  licksEmptyText,
  searchLicks,
  lickSubtitle,
  lickTitle,
  newLick,
  showsOnlyTrack,
} from "./licks";
import {
  type FavoriteView,
  type FindCandidate,
  type RecentView,
  candidateLabel,
  fileName,
  findBlocker,
  savedSubtitle,
  savedTitle,
  scoreStar,
  searchSaved,
  sectionCount,
  sortByTitle,
  starLook,
  withFavorite,
  type FavoriteTrack,
  favoriteTrackToShow,
  withFavoriteTrack,
} from "./favorites";
import {
  type FingeringLookup,
  type FingeringReport,
  type FormReport,
  type FormTrack,
  type IndexedBars,
  type RepeatsData,
  FINGER_COLORS,
  DEFAULT_FINGER_COLORS,
  PREF_FINGER_COLORS,
  parseFingerColors,
  setFingerColors,
  type FingeringStyle,
  PREF_FINGERING_STYLE,
  besideBadge,
  FINGER_NAMES,
  beatOnset,
  blockColor,
  blockLabel,
  buildFingeringLookup,
  buildFormBands,
  compactSequence,
  findAssignment,
  fingerColor,
  formColor,
  formLabelSummary,
  formTrackAt,
  hasFingering,
  hasRepeatInfo,
  hexToRgb,
  indexMasterBars,
  parseFingeringStyle,
  repeatsSummary,
  sectionBadgeText,
  sectionsAround,
  simileBars,
  simileHeading,
  simileLabel,
} from "./analysis";
import {
  DEFAULT_SIMILARITY,
  type DuplicateGroup,
  type LibraryDuplicates,
  MIN_SIMILARITY,
  clusterHeading,
  copyCredits,
  copyFlags,
  copyFormat,
  duplicatesUrl,
  groupSummary,
  moreText,
  notHashedText,
  notesLine,
  relationText,
  thresholdText,
  totalText,
} from "./duplicates";
import { type FileEntry, type Listing, breadcrumbs as breadcrumbTrail, entryIcon, filesUrl, tuneLabel, type TuneEntry } from "./browser";
import { postEventStream } from "./eventStream";
import { type LibraryEvent, followLibraryEvents } from "./libraryEvents";
import { RECENTLY_ADDED_LIMIT, groupByDay, mergedNewCount, recentlyAddedQuery } from "./recentlyAdded";
import {
  type InstrumentPref,
  type InstrumentRange,
  type InstrumentTrack,
  type ResolvedView,
  type SoundingNote,
  type TickCacheLike,
  type TrackLike,
  PREF_INSTRUMENT,
  PREF_INSTRUMENT_RANGE,
  beatsAtTick,
  defaultTrack,
  fretCount,
  fretboardLayout,
  fretboardNotesSvg,
  fretboardPassageSvg,
  type FingeredNote,
  passageTopFret,
  fretboardScaleSvg,
  fretboardSvg,
  instrumentTrack,
  notesKey,
  notesSummary,
  parseInstrumentPref,
  parseInstrumentRange,
  pianoLayout,
  pianoRange,
  pianoSvg,
  scaleMarksKey,
  resolveView,
  soundingNotes,
} from "./instrument";
import {
  type Highway,
  type HighwayCacheLike,
  type HighwayNote,
  type NoteColoring,
  type PlaybackClock,
  EMPTY_HIGHWAY,
  PREF_GAME_COLORS,
  PREF_GAME_LOOKAHEAD,
  buildHighway,
  clockTime,
  formatLookahead,
  parseLookahead,
  parseNoteColoring,
  tickToMs,
} from "./highway";
import { drawCentredText, drawGame } from "./game";
import {
  type LangPref,
  LANG_NAMES,
  detectLang,
  lang,
  parseLangPref,
  resolveLang,
  systemLanguages,
  t,
  translateKey,
} from "./i18n";
import { downloadUrl, fileNameFromDisposition, inDesktopApp, saveBlob, saveFromUrl, trackFileName } from "./save";
import { readLangMirror, saveLanguage } from "./serverSettings";
import {
  parseSettingsSection,
  PREF_SETTINGS_SECTION,
  sectionForKey,
  type SettingsSection,
} from "./settingsSections";
import { DEFAULT_RENAME_PATTERN, type SaveItem } from "./metadataEdit";
import { isMetadataEditorOpen, openMetadataEditor } from "./metadataDialog";
import { isOrganizerOpen, openOrganizer, type OrganizerHooks, resumeOrganizer } from "./organizeDialog";
import { type DroppedPart, type EditCheck, type EditSavedBase, acceptedOf, droppedParts, orderLines } from "./fileEdit";
import { confirmFileEdit, isFileEditDialogOpen } from "./fileEditDialog";
import { type ApplyResult, DEFAULT_LAYOUT as DEFAULT_FOLDER_LAYOUT, folderLeft, movedPaths } from "./organizePlan";
import { Selection, capFiles } from "./selection";
import { attachSelection, editButton, rowCheckbox } from "./selectionView";
import { initGearPage } from "./gearPage";
import { initPresetPage } from "./presetPage";
import { initSetupFilesPage } from "./setupFilesPage";
import {
  type Tag,
  type TagQuery,
  groupByNamespace,
  groupNamespace,
  isTagQuerySet,
  matchesTags,
  parseTagWords,
  tagLabel,
  tagQuery,
  tagsOf,
} from "./tags";
import {
  TagFilterMenu,
  TagStore,
  openTagEditor,
  refreshChips,
  refreshTagEditor,
  tagButton,
  tagChips,
} from "./tagsView";
import { initTagsPage } from "./tagsPage";
import { closePopover } from "./popover";
import { baseName, displayPath, separatorOf, shownFolder } from "./paths";
import { bandStatuses } from "./bands";
import { openBandStatus, statusLabel } from "./bandStatus";
import { initBandsPage } from "./bandsPage";
import { initGigsPage } from "./gigsPage";
import { BandFilterMenu, bandVocabulary } from "./bandFilterMenu";
import { type BandQuery, bandQuery, bandTags, isBandQuerySet, matchesBands, parseBandWords } from "./bandFilter";
import { BandStore, initPlayersView } from "./bandsView";
import { type ScoreLike, initSetupsView } from "./setupsView";
import { initScalesView } from "./scalesView";
import { BeatTexts } from "./beatTexts";
import { type TickLookup, type TimelineScore, type TimelineStep, playedSteps, sectionSpans } from "./timeline";
import { initTimelineView } from "./timelineView";
import { moodGradient, moodSlices, type PlayedMoodSlice } from "./mood";
import { initMixerView } from "./mixerView";
import { initAudioSource } from "./audioSourceView";
import { EMPTY_MIX, type MixerState, exportMix, isSilenced, levelFromAlphaTab, setTrackMix } from "./mixer";
import { type MergeSaved, orderWithMerged } from "./merge";
import { initMergeView } from "./mergeView";
import { type OrderedTrack, type TrackOrder, fileOrder, inOrder, isFileOrder, resolveOrder, savedOrder } from "./trackOrder";
import { type TrackRemap, orderRemap, remapTab } from "./trackRemap";
import { type TrackMenuItem, initTrackMenu } from "./trackMenu";
import { initRemoveTracksView } from "./removeTracksView";
import { canWriteLyrics, lyricLines } from "./lyricsEdit";
import { initLyricsEditView } from "./lyricsEditView";
import { type ChordBeat, type ChordChange, PendingChords, canWriteChords } from "./chordEdit";
import { type BeatChordEdit, initChordEditView } from "./chordEditView";
import { midiFileName, midiRequest, singingTracks } from "./midiExport";
import { EngineSwitch, PREF_SCORE_ENGINE, type ScoreEngineName, parseScoreEngine, viewChanges } from "./renderer/engine";
import { ScoreRenderer, type ScoreSource } from "./renderer/scoreRenderer";
import { shownChords } from "./renderer/chords";
import { fingerMarks } from "./renderer/fingers";
import {
  DEFAULT_OUTSIDE_COLOR,
  PREF_SCALE_DIAGRAMS,
  PREF_SCALE_OUTSIDE,
  PREF_SCALE_OUTSIDE_COLOR,
  type ScaleStyle,
  outsideColorFrom,
  parseScaleDiagrams,
  shownScales,
} from "./renderer/scales";

// Files checked for a batch edit, one selection per list (Part 15.4; wired
// in "Editing files' info" below).
const searchSelection = new Selection();
const favoritesSelection = new Selection();
const recentsSelection = new Selection();
const addedSelection = new Selection();
const browseSelection = new Selection();
const fileSelections = [searchSelection, favoritesSelection, recentsSelection, addedSelection, browseSelection];
/** The server lets files be edited (`--allow-edit`): ✎, Select, Edit info. */
let allowEdit = false;
/** What the Recent, Recently added and Browse lists show: their "Select all". */
let recentPathsShown: string[] = [];
let addedPathsShown: string[] = [];
let browseFilesShown: string[] = [];
/** The user's tags and the files' (Part 14; wired in "Tags" below). */
const tagStore = new TagStore({
  toast: (kind, title, detail) => showToast(kind, title, detail),
  apiError: (res) => parseApiError(res),
});

// ── DOM refs ──────────────────────────────────────────────────────────────────
const atContainer       = document.getElementById("alphatab")!;
const placeholder       = document.getElementById("placeholder")!;
const sidebar           = document.getElementById("sidebar")!;
const sidebarToggle     = document.getElementById("sidebar-toggle") as HTMLButtonElement;
const trackList         = document.getElementById("track-list")!;
const hideEmptyTracks   = document.getElementById("hide-empty-tracks") as HTMLInputElement;
const scoreTitle        = document.getElementById("score-title")!;
const fileInput         = document.getElementById("file-input") as HTMLInputElement;
const zoomSlider        = document.getElementById("zoom-slider") as HTMLInputElement;
const zoomValue         = document.getElementById("zoom-value")!;
const playBtn           = document.getElementById("play-btn") as HTMLButtonElement;
const stopBtn           = document.getElementById("stop-btn") as HTMLButtonElement;
const transportPos      = document.getElementById("transport-pos")!;
const transportTime     = document.getElementById("transport-time")!;
const tempoSlider       = document.getElementById("tempo-slider") as HTMLInputElement;
const tempoValue        = document.getElementById("tempo-value")!;
const tempoBpm          = document.getElementById("tempo-bpm")!;
const loopBtn           = document.getElementById("loop-btn") as HTMLButtonElement;
const loopSetBtn        = document.getElementById("loop-set-btn") as HTMLButtonElement;
const loopRange         = document.getElementById("loop-range")!;
const loopRangeLabel    = document.getElementById("loop-range-label")!;
const practiceStatusBtn = document.getElementById("practice-status") as HTMLButtonElement;
const loopClearBtn      = document.getElementById("loop-clear-btn") as HTMLButtonElement;
const selectionMenu     = document.getElementById("selection-menu") as HTMLDetailsElement;
const selectionMenuPanel = document.getElementById("selection-menu-panel")!;
const countInBtn        = document.getElementById("count-in-btn") as HTMLButtonElement;
const metronomeBtn      = document.getElementById("metronome-btn") as HTMLButtonElement;
const statusBar         = document.getElementById("status-bar")!;
const scoreContainer    = document.getElementById("score-container")!;
const repeatsDivider    = document.getElementById("repeats-divider")!;
const repeatsLabel      = document.getElementById("repeats-label")!;
const repeatsInfo       = document.getElementById("repeats-info")!;
const expandSeqBtn      = document.getElementById("expand-sequence-btn") as HTMLButtonElement;
const sequenceList      = document.getElementById("sequence-list")!;
const repeatsBtn        = document.getElementById("repeats-btn") as HTMLButtonElement;
const formBtn           = document.getElementById("form-btn") as HTMLButtonElement;
const formLegend        = document.getElementById("form-legend")!;
const formDivider       = document.getElementById("form-divider")!;
const formSidebarLabel  = document.getElementById("form-sidebar-label")!;
const formTrackWrap     = document.getElementById("form-track-select-wrap")!;
const formTrackSelect   = document.getElementById("form-track-select") as HTMLSelectElement;
const formInfo          = document.getElementById("form-info")!;
const findDivider       = document.getElementById("find-divider")!;
const findLabel         = document.getElementById("find-label")!;
const findInfo          = document.getElementById("find-info")!;
const fingeringButtons  = document.querySelectorAll<HTMLButtonElement>(".fingering-btn");
const markersDivider    = document.getElementById("markers-divider")!;
const markersLabel      = document.getElementById("markers-label")!;
const markersSearchWrap = document.getElementById("markers-search-wrap")!;
const markersSearch     = document.getElementById("markers-search") as HTMLInputElement;
const markersList       = document.getElementById("markers-list")!;

// ── Toast notifications + loading spinner ────────────────────────────────────
const toastContainer  = document.getElementById("toast-container")!;
const globalLoading   = document.getElementById("global-loading")!;
const globalLoadingMsg = document.getElementById("global-loading-msg")!;

type ToastKind = "success" | "error" | "info";

/** A toast's button doing something (and closing it). */
interface ToastAction {
  label: string;
  run(): void;
}

/** A toast shown: close it early, or ask whether it still shows. */
interface ToastHandle {
  dismiss(): void;
  shown(): boolean;
}

function showToast(
  kind: ToastKind,
  title: string,
  detail?: string,
  timeoutMs?: number,
  action?: ToastAction,
): ToastHandle {
  const toast = document.createElement("div");
  toast.className = `toast ${kind}`;

  const icon = document.createElement("span");
  icon.className = "toast-icon";
  icon.textContent = kind === "success" ? "✓" : kind === "error" ? "✕" : "ℹ";

  const body = document.createElement("div");
  body.className = "toast-body";

  const titleEl = document.createElement("div");
  titleEl.className = "toast-title";
  titleEl.textContent = title;
  body.appendChild(titleEl);

  if (detail) {
    const detailEl = document.createElement("div");
    detailEl.className = "toast-detail";
    detailEl.textContent = detail;
    body.appendChild(detailEl);
  }

  const close = document.createElement("button");
  close.className = "toast-close";
  close.setAttribute("aria-label", "Close notification");
  close.textContent = "✕";

  let shown = true;
  const dismiss = (): void => {
    if (!shown) return;
    shown = false;
    toast.classList.remove("visible");
    setTimeout(() => toast.remove(), 200);
  };

  toast.append(icon, body);
  if (action) {
    const button = document.createElement("button");
    button.className = "toast-action";
    button.type = "button";
    button.textContent = action.label;
    button.addEventListener("click", () => {
      dismiss();
      action.run();
    });
    toast.append(button);
  }
  toast.append(close);
  toastContainer.appendChild(toast);
  requestAnimationFrame(() => toast.classList.add("visible"));

  close.addEventListener("click", dismiss);
  const timeout = timeoutMs ?? (kind === "error" ? 6000 : 3500);
  if (timeout > 0) setTimeout(dismiss, timeout);
  return { dismiss, shown: () => shown };
}

/**
 * Parse a fetch response as an `ApiError` payload `{ error, detail }`.
 * Falls back to the HTTP status text when the body is empty or malformed.
 */
async function parseApiError(res: Response): Promise<{ error: string; detail: string }> {
  try {
    const body = await res.json() as { error?: string; detail?: string };
    return {
      error: body.error ?? res.statusText ?? "Request failed",
      detail: body.detail ?? "",
    };
  } catch {
    return { error: res.statusText || "Request failed", detail: "" };
  }
}

let loadingDepth = 0;
function showLoading(message: string): void {
  loadingDepth++;
  globalLoadingMsg.textContent = message;
  globalLoading.classList.add("visible");
}
function hideLoading(): void {
  loadingDepth = Math.max(0, loadingDepth - 1);
  if (loadingDepth === 0) globalLoading.classList.remove("visible");
}

// 🎛 Gear (Part 12): the gear and the presets, their own modules, refreshed
// when the tab or a section shows. Made early: `switchTo` may run before
// the end of this file.
const presetPage = initPresetPage({ toast: showToast, apiError: parseApiError });
const gearPage = initGearPage({
  toast: showToast,
  apiError: parseApiError,
  // Preset cards show the gear's names and controls.
  onChange: () => void presetPage.refresh(),
});
const setupFilesPage = initSetupFilesPage({
  toast: showToast,
  apiError: parseApiError,
  open: (path) => void openFilePath(path),
});
initPanelNav(document.getElementById("gear-page")!, (panel) => {
  if (panel === "presets") void presetPage.refresh();
  else if (panel === "setups") void setupFilesPage.refresh();
  else void gearPage.refresh();
});

/** Insert a small spinner+label under a sidebar section while its data loads. */
function makeSidebarSpinner(text: string): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sidebar-loading";
  const sp = document.createElement("span");
  sp.className = "spinner";
  const label = document.createElement("span");
  label.textContent = text;
  wrap.append(sp, label);
  return wrap;
}

// ── Persisted preferences ─────────────────────────────────────────────────────
const PREF_MODE      = "staveProfile";
const PREF_LAYOUT    = "layoutMode";
const PREF_SCALE     = "scale";
const PREF_SOUNDFONT = "soundFontUrl";

/** Settings › Keyboard: the shortcuts as changed (keymap.ts JSON). */
const PREF_KEYMAP = "keymap";

/** The keyboard shortcuts in use; Settings › Keyboard changes them. */
let keymap: Keymap = loadKeymap();

function loadKeymap(): Keymap {
  try {
    const raw = browserStorage()?.getItem(PREF_KEYMAP) ?? null;
    return raw === null ? DEFAULT_KEYMAP : keymapFromJson(JSON.parse(raw)).keymap;
  } catch {
    return DEFAULT_KEYMAP;
  }
}

/** " (g)" after a tooltip: the action's first key, or nothing without one. */
function shortcutHint(action: KeyAction): string {
  const key = keymap.keys[action][0];
  return key === undefined ? "" : ` (${strokeLabel(key, keyNames())})`;
}

/** Tooltips naming their shortcut (`data-shortcut`): the translated text
 * and the action's key now. */
function refreshShortcutTitles(): void {
  document.querySelectorAll<HTMLElement>("[data-shortcut]").forEach((element) => {
    const base = element.dataset.i18nTitle;
    if (base === undefined) return;
    element.title = translateKey(base) + shortcutHint(element.dataset.shortcut as KeyAction);
  });
}
refreshShortcutTitles();

const DEFAULT_MODE   = "notation-tab";
const DEFAULT_LAYOUT = "page";
const DEFAULT_SCALE  = "1";
/** alphaTab's own small GM SoundFont (~1 MB), copied into `dist/assets/` by
 * the alphaTab vite plugin. Used when the server has no SoundFont configured. */
const BUNDLED_SOUNDFONT = "/assets/soundfont/sonivox.sf3";
const BUNDLED_SOUNDFONT_LABEL = "Sonivox (bundled)";

const staveProfileMap: Record<string, alphaTab.StaveProfile> = {
  "notation-tab": alphaTab.StaveProfile.ScoreTab,
  "notation":     alphaTab.StaveProfile.Score,
  "tab":          alphaTab.StaveProfile.Tab,
};

const layoutModeMap: Record<string, alphaTab.LayoutMode> = {
  "page":       alphaTab.LayoutMode.Page,
  "horizontal": alphaTab.LayoutMode.Horizontal,
};

const initStaveProfile = staveProfileMap[localStorage.getItem(PREF_MODE) ?? ""] ?? alphaTab.StaveProfile.ScoreTab;
const initLayoutMode   = layoutModeMap[localStorage.getItem(PREF_LAYOUT) ?? ""] ?? alphaTab.LayoutMode.Page;
const initScoreTheme   = parseScoreTheme(readPref(PREF_SCORE_THEME));
const initScale        = parseFloat(localStorage.getItem(PREF_SCALE) ?? "1");

// ── alphaTab initialisation ───────────────────────────────────────────────────
const api = new alphaTab.AlphaTabApi(atContainer, {
  core: { includeNoteBounds: true },
  // Player in automatic mode: scores with an embedded backing track (GP8)
  // play the original audio; others fall back to the SoundFont synthesizer.
  // The SoundFont URL is resolved asynchronously (server font vs bundled),
  // see `resolveSoundFont()` below.
  player: {
    playerMode: alphaTab.PlayerMode.EnabledAutomatic,
    soundFont: null,
    // A vertical bar glides along what is played, over a tint of its bar
    // (styles/layout.css); the score scrolls when it leaves the view. The
    // score scrolls in its container, not the page (alphaTab's default).
    enableCursor: true,
    enableAnimatedBeatCursor: true,
    enableElementHighlighting: false,
    scrollElement: scoreContainer,
    scrollMode: alphaTab.ScrollMode.OffScreen,
  },
  display: {
    scale:        initScale,
    staveProfile: initStaveProfile,
    layoutMode:   initLayoutMode,
    resources:    { ...SCORE_THEMES[initScoreTheme].colors },
  },
});
showScorePage(initScoreTheme);

// ── Synth or recording (audio sync). Its deps read state declared further
// down: only called once a score loads.
const audioSource = initAudioSource({
  api,
  path: () => currentScorePath,
  embedded: () => scoreHasBackingTrack,
  transposed: () => transposeSemitones !== 0,
  countIn: () => isToggleOn(countInBtn),
  metronome: () => isToggleOn(metronomeBtn),
  toggleEditor: () => setTapOpen(!tapOpen),
  changed: (synthAgain) => {
    // A new synthesizer loads the SoundFont again.
    if (synthAgain) soundFontReady = false;
    applyClickAvailability();
    updateTransportButtons();
    mixerView.refresh();
    // The tap editor's tab is there while a recording plays.
    refreshInstrument();
  },
  error: (title, detail) => showToast("error", title, detail),
  parseError: (res) => parseApiError(res),
});

/** What alphaTab draws for `mode`: a score without a tab (ABC) shows its
 * standard notation whatever the mode. */
function profileFor(mode: string, score: alphaTab.model.Score | null = api.score): alphaTab.StaveProfile {
  if (isNotationOnly(score)) return alphaTab.StaveProfile.Score;
  return staveProfileMap[mode] ?? alphaTab.StaveProfile.ScoreTab;
}

/** Each tab's note edits (docs/Roadmap-editor.md), with the shape of the
 * score they were made on, until saved into the file (or the page goes). */
const editHistories = new Map<string, { history: EditHistory; shape: string }>();

const shapeOf = (score: alphaTab.model.Score): string =>
  JSON.stringify([score.masterBars.length, score.tracks.map((track) => [track.name, track.staves.length])]);

/** The loaded tab's edits, when it has some. */
function editsOfScore(): { key: string; history: EditHistory; shape: string } | null {
  const tab = currentScoreId ? findBySession(tabs, currentScoreId) : undefined;
  const edits = tab && editHistories.get(tab.key);
  return tab && edits ? { key: tab.key, ...edits } : null;
}

// A tab's score loaded again is the file's: its edits are done again, before
// anything changes the view (transposition, chord shapes, removed bass).
api.scoreLoaded.on((score) => {
  const edits = editsOfScore();
  if (!edits) return;
  if (edits.shape !== shapeOf(score)) {
    editHistories.delete(edits.key);
    showToast("info", t("editor.dropped"), t("editor.dropped.detail"));
    return;
  }
  edits.history.replay(score, api.settings);
});
api.scoreLoaded.on(() => refreshNoteEditsBar());

// Before the score is rendered.
api.scoreLoaded.on((score) => {
  document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((button) => {
    button.disabled = isNotationOnly(score);
  });
  // A tuning legend says nothing without a tab.
  const elements = api.settings.notation.elements;
  const legendShown = elements.get(alphaTab.NotationElement.GuitarTuning) ?? true;
  if (isNotationOnly(score)) elements.set(alphaTab.NotationElement.GuitarTuning, false);
  else elements.delete(alphaTab.NotationElement.GuitarTuning);
  const profile = profileFor(localStorage.getItem(PREF_MODE) ?? DEFAULT_MODE, score);
  if (api.settings.display.staveProfile === profile && legendShown !== isNotationOnly(score)) return;
  api.settings.display.staveProfile = profile;
  api.updateSettings();
});
(window as unknown as Record<string, unknown>).__api = api; // debug hook

// ── Score drawn by (Settings › Score & tabs): alphaTab, or our renderer ───────
// Ours takes alphaTab's place inside its API (renderer/scoreRenderer.ts):
// alphaTab still loads and plays the score, and reads our positions for its
// cursor, clicks and loops. Print and image export make renderers of their
// own: alphaTab's.

/** The file of the score alphaTab last loaded, for ours to draw. */
let drawnSource: ScoreSource | null = null;
let loadedScores = 0;
const engineNotice = document.getElementById("engine-notice")!;
const engineNoticeText = document.getElementById("engine-notice-text")!;

/** What Settings add to the scales' names in our renderer. */
function scaleStyle(): ScaleStyle {
  return {
    diagrams: parseScaleDiagrams(readPref(PREF_SCALE_DIAGRAMS)),
    outside: readPref(PREF_SCALE_OUTSIDE) === "on",
    outsideColor: outsideColorFrom(readPref(PREF_SCALE_OUTSIDE_COLOR)) ?? DEFAULT_OUTSIDE_COLOR,
  };
}
// Overlays › Repeat signs: only our renderer draws them.
const PREF_REPEAT_SIGNS = "repeatSigns";
const repeatSignsButtons = document.querySelectorAll<HTMLButtonElement>(".repeat-signs-btn");
let repeatSigns = readPref(PREF_REPEAT_SIGNS) === "on";


const ourRenderer = new ScoreRenderer({
  source: () => drawnSource,
  showGlyphs: (svg) => { document.getElementById("renderer-glyphs")!.innerHTML = svg; },
  // The "Colored" fingering too.
  fingering: () => (coloredNotes.size === 0 ? null : {
    colors: FINGER_COLORS.slice(1).join(","),
    marks: fingerMarks(coloredNotes.keys()),
  }),
  repeats: () => repeatSigns,
  // Overlays › Scales: the page's passages and names.
  scales: () => {
    const marks = scalesView.marks();
    return marks && shownScales(marks, transposeSemitones, scaleStyle());
  },
  // Detected chords and hand edits are only on the model.
  chords: (score) => shownChords(score, chordsMode !== "off" || ((currentScoreId && pendingChordsBySession.get(currentScoreId)?.count) || 0) > 0),
  failed: (error) => {
    // alphaTab draws this score; the next one is tried again.
    showToast("error", t("engine.failed"), error instanceof Error ? error.message : String(error));
    engineSwitch.use("alphatab");
  },
});
const engineSwitch = new EngineSwitch(api.renderer as unknown as { instance: ScoreRenderer | undefined }, ourRenderer);

/** The buttons as chosen; off and disabled while alphaTab draws. */
function showRepeatSigns(): void {
  const available = engineSwitch.current === "guitar-io";
  const shown = available && repeatSigns ? "on" : "off";
  repeatSignsButtons.forEach((button) => {
    const on = button.dataset.repeatSigns === shown;
    button.classList.toggle("active", on);
    button.setAttribute("aria-pressed", String(on));
    button.disabled = !available;
    button.title = available ? t(`repeatSigns.${button.dataset.repeatSigns === "on" ? "on" : "off"}.title`) : t("repeatSigns.needsRenderer");
  });
  refreshMenuBadges();
}

repeatSignsButtons.forEach((button) => {
  button.addEventListener("click", () => {
    const on = button.dataset.repeatSigns === "on";
    if (on === repeatSigns) return;
    repeatSigns = on;
    writePref(PREF_REPEAT_SIGNS, on ? "on" : "off");
    showRepeatSigns();
    if (api.score && scoreReady) api.render();
  });
});

/** Edit mode is on: only alphaTab shows what's changed. */
let editingScore = false;

function savedEngine(): ScoreEngineName {
  return editingScore ? "alphatab" : parseScoreEngine(readPref(PREF_SCORE_ENGINE));
}

/** Draw as Settings say; whether the score is being drawn again for it. */
function applyScoreEngine(): boolean {
  const redrawn = engineSwitch.use(savedEngine());
  showRepeatSigns();
  return redrawn;
}
applyScoreEngine();

// Before the new score is rendered. The same id can hold a rewritten file:
// each load is a file of its own.
api.scoreLoaded.on(() => {
  const id = currentScoreId;
  loadedScores += 1;
  drawnSource = id === null ? null : {
    key: `${loadedScores}:${id}`,
    bytes: async () => {
      const response = await fetch(`/api/score/${id}/raw`);
      if (!response.ok) throw new Error((await parseApiError(response)).error);
      return new Uint8Array(await response.arrayBuffer());
    },
  };
  applyScoreEngine();
});

/** What the view adds to the file isn't in our drawing: say so. */
function showEngineNotice(): void {
  // Also after a failed drawing handed the score back to alphaTab.
  showRepeatSigns();
  const missing = engineSwitch.current === "alphatab" || !api.score ? [] : viewChanges({
    transpose: transposeSemitones !== 0,
    chordShapes: chordPicks.length > 0,
    bass: bassRemovals.length > 0,
    lyrics: lyricSources.size > 0,
    setups: beatTexts.has("setup"),
    edits: (editsOfScore()?.history.ops.length ?? 0) > 0,
  });
  // Notes changed here (not in the file) aren't misread ones.
  const notesChangedHere = missing.some((change) => change === "transpose" || change === "chordShapes" || change === "bass");
  const lost = engineSwitch.current === "alphatab" || notesChangedHere ? 0 : ourRenderer.lostNotes;
  const texts: string[] = [];
  if (lost > 0) texts.push(t("engine.lostNotes", { count: lost }));
  if (missing.length > 0) {
    texts.push(t("engine.notice", { changes: missing.map((change) => t(`engine.change.${change}`)).join(", ") }));
  }
  engineNotice.hidden = texts.length === 0;
  engineNoticeText.textContent = texts.join(" ");
}
api.postRenderFinished.on(showEngineNotice);
document.getElementById("engine-notice-back")!.addEventListener("click", () => {
  writePref(PREF_SCORE_ENGINE, "alphatab");
  applyScoreEngine();
});

// ── Track setups (Part 12.3): Tracks sidebar › Setups, Overlays › Setups ─────
// The text above beats, shared by Overlays › Setups and Overlays › Scales.
const beatTexts = new BeatTexts();

// Its deps read state declared further down: only called once the page runs.
const setupsView = initSetupsView({
  toast: showToast,
  apiError: parseApiError,
  score: () => api.score as unknown as ScoreLike | null,
  shownTracks: () => api.tracks.map((track) => track.index),
  render: () => api.render(),
  texts: beatTexts,
  path: () => currentScorePath,
  title: () => api.score?.title || currentFileName || "",
  choices: () => activeScoreTab(tabs)?.setups ?? null,
  setChoices: (choices) => {
    const tab = activeScoreTab(tabs);
    if (!tab) return;
    tabs = updateTab(tabs, tab.key, { setups: choices });
    persistTabs();
  },
  jumpToBar: (bar) => jumpToMeasure(bar),
  loopStart: () => loopBars?.firstBar ?? null,
  changed: () => {
    timelineView.refresh();
    playersView.render();
  },
});

// ── Bands (Part 21): Tracks sidebar › Players, Favorites › Bands ─────────────
const bandStore = new BandStore({ toast: showToast, apiError: parseApiError });
/** The band words typed (English, and the UI language's). */
const BAND_WORDS = bandVocabulary();
const playersView = initPlayersView(bandStore, {
  path: () => currentScorePath,
  trackNames: () => api.score?.tracks.map((track) => track.name) ?? null,
  shownTracks: () => api.tracks.map((track) => track.index),
  setupsOf: (track) => setupsView.ofTrack(track),
  openBands: () => {
    void switchTo(FAVORITES);
    showPanel(favoritesPage, "bands");
  },
  songsChanged: () => updateScoreBand(),
});
const bandsPage = initBandsPage(bandStore, {
  open: (path) => void openFilePath(path),
  songsChanged: () => void playersView.load(),
  bandTags: () => (tagStore.available ? bandTags(tagStore.catalog, BAND_WORDS) : null),
  tagsConverted: () => void refreshTags(),
});
const scoreBandBtn = document.getElementById("score-band-btn") as HTMLButtonElement;
const gigsPage = initGigsPage(bandStore);
bandStore.onChange(() => {
  document.documentElement.classList.toggle("has-bands", bandStore.available && bandStore.catalog.bands.length > 0);
  bandsPage.render();
  gigsPage.render();
  updateScoreBand();
  // Declared further down: only called once the page runs.
  bandFiltersChanged();
});

/** The score bar's 👥, for the open score: its status in the band that
 * plays it, or how many do. */
function updateScoreBand(): void {
  scoreBandBtn.hidden = !bandStore.available || bandStore.catalog.bands.length === 0 || !scoreReady;
  if (scoreBandBtn.hidden) return;
  scoreBandBtn.disabled = currentScorePath === null;
  const playing = bandStatuses(bandStore.catalog, playersView.songs());
  const only = playing.length === 1 ? playing[0] : null;
  scoreBandBtn.textContent = only ? `👥 ${statusLabel(only.status)}` : playing.length > 0 ? `👥 ${playing.length}` : "👥";
  if (only) scoreBandBtn.dataset.color = only.band.color;
  else delete scoreBandBtn.dataset.color;
  const names = playing.map(({ band, status }) => `${band.name}: ${statusLabel(status)}`).join(", ");
  scoreBandBtn.title = currentScorePath === null ? t("players.diskOnly") : names ? t("bands.status.score", { bands: names }) : t("bands.status.edit");
  scoreBandBtn.setAttribute("aria-label", scoreBandBtn.title);
}
scoreBandBtn.addEventListener("click", () => {
  if (currentScorePath !== null) void openBandStatus(bandStore, scoreBandBtn, [currentScorePath], refreshBands);
});

/** Set where the checked files stand in the bands (at most what one request
 * takes). */
function setBandStatus(paths: string[], anchor: HTMLElement): void {
  const { paths: some, capped } = capFiles(paths);
  if (capped) showToast("info", t("select.capped", { count: some.length }));
  void openBandStatus(bandStore, anchor, some, refreshBands);
}

/** The people, bands and songs, and the open score's, again. */
async function refreshBands(): Promise<void> {
  await bandStore.refresh();
  await playersView.load();
}

// ── Track timeline (Part 13.1): bottom panel, beside the instrument view ─────
const timelineView = initTimelineView({
  score: () => api.score as unknown as TimelineScore | null,
  // From `scoreLoaded` until `midiLoaded` the tick cache is the last score's.
  playedSteps: () => (tickCacheStale || !api.tickCache ? null : playedSteps(api.tickCache.masterBars as unknown as TickLookup[])),
  shownTracks: () => api.tracks.map((track) => track.index),
  sections: () => activeFormTrack()?.sections ?? [],
  setupFlags: () => setupsView.flags(),
  jumpToBar: (bar, tick) => jumpToMeasure(bar, tick),
  loopBars: (firstBar, lastBar) => applyLoopBars({ firstBar, lastBar }),
  loopSteps: (first, last) => applyLoopSteps(first, last),
  loopRange: () => loopBars,
  loopTicks: () => api.playbackRange,
  order: () => trackOrder ?? fileOrder(api.score?.tracks.length ?? 0),
  setOrder: (order) => applyTrackOrder(order, true),
  canWriteOrder: () => canEditScore(),
  writeOrder: () => void writeTrackOrder(),
  barEfforts: (track) => barEffortsOf(track),
  mood: () => scoreMood,
  // Only called once the page is up, after `mergeView` below exists.
  mergeRow: () => mergeView.row(),
});
api.scoreLoaded.on(() => timelineView.scoreLoaded());

// ── Merge two tracks (timeline › ⊕): a new track written into the file ──────
const mergeView = initMergeView({
  tracks: () => {
    const score = api.score;
    if (!score) return null;
    const drums = new Set(score.tracks.filter((track) => track.staves.every((staff) => staff.isPercussion)).map((track) => track.index));
    return { names: score.tracks.map((track) => track.name), drums };
  },
  order: () => trackOrder ?? fileOrder(api.score?.tracks.length ?? 0),
  sessionId: () => currentScoreId,
  saveBlocked: () => {
    if (!allowEdit) return t("merge.blocked.edit");
    if (currentScorePath === null) return t("merge.blocked.upload");
    // The new track would be a reason to drop the waiting note edits.
    return (editsOfScore()?.history.ops.length ?? 0) > 0 ? t("noteEdit.pending") : null;
  },
  sections: () => sectionSpans(activeFormTrack()?.sections ?? [], api.score?.masterBars.length ?? 0),
  markers: () =>
    api.score?.masterBars.map((bar) => (bar.section ? bar.section.text.trim() || bar.section.marker.trim() || null : null)) ?? [],
  changed: () => timelineView.refresh(),
  saved: (result, first, second) => showMergedTrack(result, first, second),
  toast: (kind, title, detail) => showToast(kind, title, detail),
  parseError: (res) => parseApiError(res),
});
api.scoreLoaded.on(() => mergeView.scoreLoaded());

// ── Mixer: bottom panel, beside the instrument view and the timeline ─────────
const mixerView = initMixerView({
  api,
  order: () => trackOrder ?? fileOrder(api.score?.tracks.length ?? 0),
  shownTracks: () => api.tracks.map((track) => track.index),
  state: () => activeScoreTab(tabs)?.mix ?? EMPTY_MIX,
  setState: (mix) => {
    const tab = activeScoreTab(tabs);
    if (!tab) return;
    tabs = updateTab(tabs, tab.key, { mix });
    persistTabs();
  },
  // The recorded audio plays instead of the synthesizer (GP8).
  backingTrack: () => audioSource.recording() || Boolean((api.score as unknown as { backingTrack?: { rawAudioFile?: unknown } } | null)?.backingTrack?.rawAudioFile),
  rebuildMidi: () => {
    tickCacheStale = true;
    api.loadMidiForScore();
  },
  readPref,
  writePref,
});
// ── Scales (Overlays › Scales): each shown track's scale, passage by passage ──
// Its deps read state declared further down: only called once a score loads.
const scalesView = initScalesView({
  score: () => api.score,
  shownTracks: () => api.tracks.map((track) => track.index),
  render: () => api.render(),
  texts: beatTexts,
  jumpToBar: (bar) => jumpToMeasure(bar),
  changed: () => {
    instrumentDrawnKey = null;
    updateInstrumentNotes(instrumentTick);
  },
});

// Before its MIDI is made: the file's levels noted, the tab's put on it.
api.scoreLoaded.on((score) => mixerView.scoreLoaded(score));
// A new model (another tab, a reload) gets the names back; the shown tracks
// decide which tracks the sidebar lists.
api.scoreLoaded.on(() => setupsView.scoreLoaded());
/** A render is going on: its beats have no bounds yet, so a playback range
 * set now (which alphaTab draws at once) throws — wait for the render. */
let renderInProgress = false;
api.renderStarted.on(() => { renderInProgress = true; });
// A loaded score is rendered next (its MIDI can be ready first).
api.scoreLoaded.on(() => { renderInProgress = true; });
api.postRenderFinished.on(() => { renderInProgress = false; });
/** Render these tracks (alphaTab starts later: the flag goes up now). */
function renderShownTracks(tracks: alphaTab.model.Track[]): void {
  // Edit mode shows one track: another one takes its place, several end it.
  if (editor.editing()) {
    if (tracks.length === 1) editor.switchTrack(tracks[0].index);
    else editor.leave(true);
  }
  renderInProgress = true;
  api.renderTracks(tracks);
}
api.renderStarted.on(() => {
  setupsView.tracksChanged();
  playersView.render();
  scalesView.tracksChanged();
  // Hidden tracks are greyed in the timeline and the mixer.
  timelineView.refresh();
  mixerView.refresh();
});

// ── Sync toolbar state from localStorage ──────────────────────────────────────
const savedMode   = localStorage.getItem(PREF_MODE)   ?? "notation-tab";
const savedLayout = localStorage.getItem(PREF_LAYOUT) ?? "page";
const savedPct    = Math.round(initScale * 100);

document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((btn) =>
  btn.classList.toggle("active", btn.dataset.mode === savedMode)
);
document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((btn) =>
  btn.classList.toggle("active", btn.dataset.layout === savedLayout)
);
zoomSlider.value      = String(savedPct);
zoomValue.textContent = `${savedPct}%`;

// ── Analysis state ────────────────────────────────────────────────────────────
// The data, texts and geometry live in `analysis.ts`; this renders them.

let repeatsData: RepeatsData | null = null;
let repeatsVisible = false;
let currentScoreId: string | null = null;
let sequenceExpanded = false;

/** The rendered master bars, from alphaTab's bounds lookup; `null` before a render. */
function renderedBars(): IndexedBars | null {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (!boundsLookup) return null;
  const indexed = indexMasterBars(boundsLookup.staffSystems ?? []);
  return indexed.byIndex.size ? indexed : null;
}

async function fetchRepeats(id: string): Promise<void> {
  repeatsDivider.style.display = "";
  repeatsLabel.style.display = "";
  repeatsInfo.innerHTML = "";
  const spinner = makeSidebarSpinner("Analyzing repeats…");
  repeatsInfo.appendChild(spinner);
  try {
    const res = await fetch(`/api/score/${id}/analysis/repeats`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Repeats analysis failed: ${err.error}`, err.detail);
      spinner.remove();
      return;
    }
    repeatsData = await res.json() as RepeatsData;
    renderRepeatsSidebar();
    if (repeatsVisible) drawRepeatsOverlay();
  } catch (e) {
    spinner.remove();
    showToast("error", "Repeats analysis failed", e instanceof Error ? e.message : String(e));
  }
}

function renderRepeatsSidebar(): void {
  if (!repeatsData) return;

  const blocks = repeatsData.repeat_blocks;

  repeatsDivider.style.display = "";
  repeatsLabel.style.display = "";
  repeatsInfo.innerHTML = "";
  repeatsJsonBtn.style.display = "";

  if (blocks.length === 0) {
    const p = document.createElement("p");
    p.style.cssText = "padding:0 10px 6px;font-size:0.78rem;color:var(--text-faint);";
    p.textContent = "(no repeat barlines)";
    repeatsInfo.appendChild(p);
  } else {
    const summary = document.createElement("p");
    summary.style.cssText = "padding:0 10px 4px;font-size:0.74rem;color:var(--text-faint);";
    summary.textContent = repeatsSummary(repeatsData);
    repeatsInfo.appendChild(summary);

    for (const [index, block] of blocks.entries()) {
      const item = document.createElement("div");
      item.className = "repeat-block-item";

      const swatch = document.createElement("span");
      swatch.className = "repeat-swatch";
      swatch.style.background = blockColor(index);

      const label = document.createElement("span");
      const { text, title } = blockLabel(block);
      label.textContent = text;
      if (title) label.title = title;

      item.append(swatch, label);
      repeatsInfo.appendChild(item);
    }
  }

  // Simile runs
  if (repeatsData.simile_runs.length > 0) {
    const simHeading = document.createElement("p");
    simHeading.style.cssText = "padding:4px 10px 2px;font-size:0.74rem;color:var(--text-faint);";
    simHeading.textContent = simileHeading(repeatsData.simile_runs);
    repeatsInfo.appendChild(simHeading);

    for (const run of repeatsData.simile_runs) {
      const item = document.createElement("div");
      item.className = "repeat-block-item";

      const glyph = document.createElement("span");
      glyph.style.cssText = "color:var(--note-text);font-weight:bold;font-size:0.88rem;flex-shrink:0;";
      glyph.textContent = "%";

      const label = document.createElement("span");
      const { text, title } = simileLabel(run);
      label.textContent = text;
      label.title = title;

      item.append(glyph, label);
      repeatsInfo.appendChild(item);
    }
  }

  if (hasRepeatInfo(repeatsData) && repeatsData.play_sequence.length > 0) {
    expandSeqBtn.style.display = "";
  }
}

function drawRepeatsOverlay(): void {
  removeRepeatsOverlay();
  if (!repeatsData || !repeatsData.repeat_blocks.length) return;
  const bars = renderedBars();
  if (!bars) return;

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.id = "repeats-overlay";
  // Cover the full rendered area.
  svg.setAttribute("width", String(bars.width + 20));
  svg.setAttribute("height", String(bars.height + 20));

  for (const [index, block] of repeatsData.repeat_blocks.entries()) {
    const color = blockColor(index);
    // open_bar and close_bar are 1-based; the bars are indexed from 0.
    const ob = bars.byIndex.get(block.open_bar - 1)?.realBounds;
    const cb = bars.byIndex.get(block.close_bar - 1)?.realBounds;
    if (!ob || !cb) continue;

    const group = document.createElementNS(svgNS, "g");
    group.setAttribute("data-block", String(index));

    // Left bracket  |—  at open bar
    appendBracket(group, svgNS, ob.x - 1, ob.y + 4, ob.x + 7, ob.x - 1, ob.y + ob.h - 4, color);

    // Right bracket  —|  at close bar, with ×N label
    const rx = cb.x + cb.w + 1;
    appendBracket(group, svgNS, rx, cb.y + 4, rx - 7, rx, cb.y + cb.h - 4, color);

    // "×N" label
    const text = document.createElementNS(svgNS, "text");
    text.setAttribute("x", String(rx - 2));
    text.setAttribute("y", String(cb.y + 1));
    text.setAttribute("fill", color);
    text.setAttribute("font-size", "10");
    text.setAttribute("font-weight", "bold");
    text.setAttribute("text-anchor", "end");
    text.setAttribute("dominant-baseline", "hanging");
    text.textContent = `×${block.plays}`;
    group.appendChild(text);

    // Volta bar markers
    for (const volta of block.volta_bars) {
      const vb = bars.byIndex.get(volta.bar - 1)?.realBounds;
      if (!vb) continue;
      const rect = document.createElementNS(svgNS, "rect");
      rect.setAttribute("x", String(vb.x));
      rect.setAttribute("y", String(vb.y));
      rect.setAttribute("width", String(vb.w));
      rect.setAttribute("height", "3");
      rect.setAttribute("fill", color);
      rect.setAttribute("opacity", "0.5");
      group.appendChild(rect);
      const voltaLabel = document.createElementNS(svgNS, "text");
      voltaLabel.setAttribute("x", String(vb.x + 3));
      voltaLabel.setAttribute("y", String(vb.y + 1));
      voltaLabel.setAttribute("fill", color);
      voltaLabel.setAttribute("font-size", "9");
      voltaLabel.setAttribute("dominant-baseline", "hanging");
      voltaLabel.textContent = volta.endings.join(",") + ".";
      group.appendChild(voltaLabel);
    }

    svg.appendChild(group);
  }

  // ── Simile mark glyphs (%) ───────────────────────────────────────────────
  for (const barNumber of simileBars(repeatsData.simile_runs)) {
    const rb = bars.byIndex.get(barNumber - 1)?.realBounds;
    if (!rb) continue;

    const simText = document.createElementNS(svgNS, "text");
    simText.setAttribute("x", String(rb.x + rb.w / 2));
    simText.setAttribute("y", String(rb.y - 3));
    simText.setAttribute("fill", "#b08800");
    simText.setAttribute("font-size", "12");
    simText.setAttribute("font-weight", "bold");
    simText.setAttribute("text-anchor", "middle");
    simText.setAttribute("dominant-baseline", "auto");
    simText.setAttribute("font-family", "system-ui,sans-serif");
    simText.textContent = "%";
    svg.appendChild(simText);
  }

  atContainer.style.position = "relative";
  atContainer.appendChild(svg);
}

function appendBracket(
  parent: SVGElement,
  ns: string,
  x: number,
  topY: number,
  tickX: number,
  vertX: number,
  botY: number,
  color: string,
): void {
  const line = (x1: number, y1: number, x2: number, y2: number): Element => {
    const element = document.createElementNS(ns, "line");
    element.setAttribute("x1", String(x1));
    element.setAttribute("y1", String(y1));
    element.setAttribute("x2", String(x2));
    element.setAttribute("y2", String(y2));
    element.setAttribute("stroke", color);
    element.setAttribute("stroke-width", "2");
    return element;
  };
  parent.append(
    line(vertX, topY, vertX, botY),
    line(x, topY, tickX, topY),
    line(x, botY, tickX, botY),
  );
}

function removeRepeatsOverlay(): void {
  document.getElementById("repeats-overlay")?.remove();
}

function renderSequence(): void {
  if (!repeatsData) return;
  sequenceList.textContent = compactSequence(repeatsData);
}

// ── Form analysis state ───────────────────────────────────────────────────────

let formData: FormReport | null = null;
let formVisible = false;
let activeFormTrackIdx = 0;

async function fetchForm(id: string): Promise<void> {
  formDivider.style.display = "";
  formSidebarLabel.style.display = "";
  formInfo.innerHTML = "";
  const spinner = makeSidebarSpinner("Analyzing form…");
  formInfo.appendChild(spinner);
  try {
    const res = await fetch(`/api/score/${id}/analysis/form`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Form analysis failed: ${err.error}`, err.detail);
      spinner.remove();
      return;
    }
    formData = await res.json() as FormReport;
    renderFormSidebar();
    updateSectionNav();
    timelineView.refresh();
    if (formVisible) {
      renderFormLegend();
      drawFormOverlay();
    }
  } catch (e) {
    spinner.remove();
    showToast("error", "Form analysis failed", e instanceof Error ? e.message : String(e));
  }
}

function activeFormTrack(): FormTrack | null {
  return formTrackAt(formData, activeFormTrackIdx);
}

function renderFormSidebar(): void {
  if (!formData || !formData.tracks.length) return;

  formDivider.style.display = "";
  formSidebarLabel.style.display = "";
  formJsonBtn.style.display = "";

  // Track selector (only when more than one track)
  if (formData.tracks.length > 1) {
    formTrackSelect.innerHTML = "";
    for (const [index, track] of formData.tracks.entries()) {
      const opt = document.createElement("option");
      opt.value = String(index);
      opt.textContent = track.name;
      formTrackSelect.appendChild(opt);
    }
    formTrackWrap.style.display = "";
  }

  renderFormInfo();
}

function renderFormInfo(): void {
  const track = activeFormTrack();
  formInfo.innerHTML = "";
  if (!track) return;

  const summary = document.createElement("p");
  summary.style.cssText = "padding:0 10px 4px;font-size:0.74rem;color:var(--text-faint);";
  summary.textContent = track.form;
  formInfo.appendChild(summary);

  for (const { label, ranges } of formLabelSummary(track)) {
    const item = document.createElement("div");
    item.className = "form-section-item";

    const swatch = document.createElement("span");
    swatch.className = "form-swatch";
    swatch.style.background = formColor(label);

    const text = document.createElement("span");
    text.title = ranges;
    text.textContent = `${label}  ${ranges}`;

    item.append(swatch, text);
    formInfo.appendChild(item);
  }
}

function renderFormLegend(): void {
  const track = activeFormTrack();
  formLegend.innerHTML = "";
  if (!track) {
    formLegend.style.display = "none";
    return;
  }

  formLegend.style.display = "";
  for (const section of track.sections) {
    const badge = document.createElement("span");
    badge.className = "form-badge";
    badge.style.background = formColor(section.label);

    const label = document.createElement("span");
    label.textContent = sectionBadgeText(section);

    const bars = document.createElement("span");
    bars.className = "badge-bars";
    bars.textContent = `${section.bar_start}–${section.bar_end}`;

    badge.append(label, bars);
    formLegend.appendChild(badge);
  }
}

function drawFormOverlay(): void {
  removeFormOverlay();
  const track = activeFormTrack();
  if (!track || !track.sections.length) return;
  const bars = renderedBars();
  if (!bars) return;

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.id = "form-overlay";
  svg.setAttribute("width", String(bars.width + 20));
  svg.setAttribute("height", String(bars.height + 20));

  for (const band of buildFormBands(track.sections, bars.byIndex)) {
    const color = formColor(band.label);

    // Translucent fill band
    const rect = document.createElementNS(svgNS, "rect");
    rect.setAttribute("x", String(band.x));
    rect.setAttribute("y", String(band.y));
    rect.setAttribute("width", String(band.w));
    rect.setAttribute("height", String(band.h));
    rect.setAttribute("fill", color);
    rect.setAttribute("opacity", "0.12");
    svg.appendChild(rect);

    // Top border line to mark the section
    const line = document.createElementNS(svgNS, "line");
    line.setAttribute("x1", String(band.x));
    line.setAttribute("y1", String(band.y));
    line.setAttribute("x2", String(band.x + band.w));
    line.setAttribute("y2", String(band.y));
    line.setAttribute("stroke", color);
    line.setAttribute("stroke-width", "2");
    line.setAttribute("opacity", "0.7");
    svg.appendChild(line);

    // Label badge on the first band of each section only
    if (band.firstOfSection) {
      const badgeH = 14;
      const badgePad = 5;
      const badgeW = band.label.length * 7 + badgePad * 2;

      const badgeRect = document.createElementNS(svgNS, "rect");
      badgeRect.setAttribute("x", String(band.x + 2));
      badgeRect.setAttribute("y", String(band.y + 2));
      badgeRect.setAttribute("width", String(badgeW));
      badgeRect.setAttribute("height", String(badgeH));
      badgeRect.setAttribute("rx", "2");
      badgeRect.setAttribute("fill", color);
      badgeRect.setAttribute("opacity", "0.85");
      svg.appendChild(badgeRect);

      const text = document.createElementNS(svgNS, "text");
      text.setAttribute("x", String(band.x + 2 + badgePad));
      text.setAttribute("y", String(band.y + 2 + badgeH - 3));
      text.setAttribute("fill", "#fff");
      text.setAttribute("font-size", "10");
      text.setAttribute("font-weight", "bold");
      text.setAttribute("font-family", "system-ui,sans-serif");
      text.textContent = band.label;
      svg.appendChild(text);
    }
  }

  atContainer.style.position = "relative";
  atContainer.appendChild(svg);
}

function removeFormOverlay(): void {
  document.getElementById("form-overlay")?.remove();
}

// ── Fingering analysis state ──────────────────────────────────────────────────

let fingeringData: FingeringReport | null = null;
let fingeringVisible = false;
let fingeringLookup: FingeringLookup = new Map();
/** How fingering shows when on (Overlays › Fingering), remembered. */
let fingeringStyle: FingeringStyle = parseFingeringStyle(readPref(PREF_FINGERING_STYLE));
/** Notes the "colored" style changed in alphaTab's model, with the finger
 * and style they had, to put back. */
const coloredNotes = new Map<alphaTab.model.Note, { finger: alphaTab.model.Fingers; style: alphaTab.model.NoteStyle | undefined }>();

async function fetchFingering(id: string): Promise<void> {
  findDivider.style.display = "";
  findLabel.style.display = "";
  findInfo.innerHTML = "";
  const spinner = makeSidebarSpinner("Analyzing fingering…");
  findInfo.appendChild(spinner);
  try {
    const res = await fetch(`/api/score/${id}/analysis/fingering`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Fingering analysis failed: ${err.error}`, err.detail);
      spinner.remove();
      return;
    }
    fingeringData = await res.json() as FingeringReport;
    fingeringLookup = buildFingeringLookup(fingeringData);
    renderFindInfo();
    if (!hasFingering(fingeringData)) {
      // Nothing to finger (no tab, as in an ABC file): no section.
      spinner.remove();
      findDivider.style.display = "none";
      findLabel.style.display = "none";
    }
    if (fingeringVisible) applyFingering();
  } catch (e) {
    spinner.remove();
    showToast("error", "Fingering analysis failed", e instanceof Error ? e.message : String(e));
  }
}

function renderFindInfo(): void {
  if (!hasFingering(fingeringData)) return;

  findDivider.style.display = "";
  findLabel.style.display = "";
  findInfo.innerHTML = "";
  findJsonBtn.style.display = "";

  for (let finger = 1; finger <= 4; finger++) {
    const item = document.createElement("div");
    item.className = "form-section-item";
    const swatch = document.createElement("span");
    swatch.className = "form-swatch";
    swatch.style.background = FINGER_COLORS[finger];
    const label = document.createElement("span");
    label.textContent = FINGER_NAMES[finger];
    item.append(swatch, label);
    findInfo.appendChild(item);
  }
}

function drawFingeringOverlay(): void {
  removeFingeringOverlay();
  if (!fingeringData) return;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (!boundsLookup) return;

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(svgNS, "svg");
  svg.id = "fingering-overlay";

  let maxY = 0, maxX = 0;

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const staffSystems: any[] = boundsLookup.staffSystems ?? [];
  for (const ss of staffSystems) {
    for (const mb of (ss.bars ?? []) as any[]) {
      const measureNum: number = (mb.index ?? 0) + 1;
      for (const barBounds of (mb.bars ?? []) as any[]) {
        const rb = barBounds.realBounds;
        if (rb) {
          maxY = Math.max(maxY, rb.y + rb.h);
          maxX = Math.max(maxX, rb.x + rb.w);
        }
        for (const beatBounds of (barBounds.beats ?? []) as any[]) {
          const notes: any[] = beatBounds.notes ?? [];
          for (const nb of notes) {
            const note = nb.note;
            if (!note) continue;
            const beat = note.beat;
            if (!beat) continue;
            const assignment = noteFinger(note, beat.voice?.bar?.staff?.track?.index ?? 0, measureNum);
            if (!assignment) continue;

            const hb = nb.noteHeadBounds;
            if (!hb) continue;

            // Beside the note head / fret number, so they stay readable.
            const { cx, cy, radius, fontSize } = besideBadge(hb);
            const color = fingerColor(assignment.finger);
            maxY = Math.max(maxY, cy + radius + 2);
            maxX = Math.max(maxX, cx + radius + 2);

            const isBarre = assignment.role !== "single";

            const circle = document.createElementNS(svgNS, "circle");
            circle.setAttribute("cx", String(cx));
            circle.setAttribute("cy", String(cy));
            circle.setAttribute("r", String(radius));
            circle.setAttribute("fill", color);
            circle.setAttribute("opacity", isBarre ? "0.7" : "0.95");
            if (isBarre) {
              circle.setAttribute("stroke", color);
              circle.setAttribute("stroke-width", "1.5");
            }
            svg.appendChild(circle);

            const text = document.createElementNS(svgNS, "text");
            text.setAttribute("x", String(cx));
            text.setAttribute("y", String(cy + 0.5));
            text.setAttribute("fill", "#fff");
            text.setAttribute("font-size", String(fontSize));
            text.setAttribute("font-weight", "bold");
            text.setAttribute("font-family", "system-ui,sans-serif");
            text.setAttribute("text-anchor", "middle");
            text.setAttribute("dominant-baseline", "middle");
            text.textContent = String(assignment.finger);
            svg.appendChild(text);
          }
        }
      }
    }
  }

  svg.setAttribute("width",  String(maxX + 20));
  svg.setAttribute("height", String(maxY + 20));
  atContainer.style.position = "relative";
  atContainer.appendChild(svg);
}

function removeFingeringOverlay(): void {
  document.getElementById("fingering-overlay")?.remove();
}

/** The "colored" style: in alphaTab's model, each assigned note gets its
 * finger (engraved beside the notation head) and the finger's color on its
 * head, its tab fret number and that number. Whether anything changed. */
function colorFingeringNotes(): boolean {
  const score = api.score;
  if (!score || coloredNotes.size > 0) return false;
  const colored = [
    alphaTab.model.NoteSubElement.StandardNotationNoteHead,
    alphaTab.model.NoteSubElement.StandardNotationEffects,
    alphaTab.model.NoteSubElement.GuitarTabFretNumber,
  ];
  for (const track of score.tracks) {
    for (const staff of track.staves) {
      for (const bar of staff.bars) {
        for (const voice of bar.voices) {
          for (const beat of voice.beats) {
            for (const note of beat.notes) {
              const assignment = noteFinger(note, track.index, bar.index + 1);
              if (!assignment) continue;
              coloredNotes.set(note, { finger: note.leftHandFinger, style: note.style });
              // 1–4 = index … pinky, alphaTab's numbering too.
              note.leftHandFinger = assignment.finger as alphaTab.model.Fingers;
              const rgb = hexToRgb(fingerColor(assignment.finger));
              if (!rgb) continue;
              const style = new alphaTab.model.NoteStyle();
              const color = new alphaTab.model.Color(rgb[0], rgb[1], rgb[2]);
              for (const element of colored) style.colors.set(element, color);
              note.style = style;
            }
          }
        }
      }
    }
  }
  return coloredNotes.size > 0;
}

/** Put back what {@link colorFingeringNotes} changed; whether it had. */
function uncolorFingeringNotes(): boolean {
  if (coloredNotes.size === 0) return false;
  for (const [note, original] of coloredNotes) {
    note.leftHandFinger = original.finger;
    note.style = original.style;
  }
  coloredNotes.clear();
  return true;
}

setFingerColors(parseFingerColors(readPref(PREF_FINGER_COLORS)));

/** New colors from Settings: kept, and put on what shows fingers. The
 * caller draws the score again. */
function changeFingerColors(colors: string[]): void {
  writePref(PREF_FINGER_COLORS, JSON.stringify(colors));
  const colored = uncolorFingeringNotes();
  setFingerColors(colors);
  if (colored) colorFingeringNotes();
  // The sidebar's swatches, when the analysis is shown.
  if (hasFingering(fingeringData)) renderFindInfo();
}

/** Show the fingering as chosen (off, beside, colored) for the score now. */
function applyFingering(): void {
  removeFingeringOverlay();
  const colored = fingeringVisible && fingeringStyle === "colored" && hasFingering(fingeringData);
  const changed = colored ? colorFingeringNotes() : uncolorFingeringNotes();
  // A re-render redraws the badges itself (postRenderFinished).
  if (changed) api.render();
  else if (fingeringVisible && fingeringStyle === "beside") drawFingeringOverlay();
}

function reflectFingeringButtons(): void {
  const shown = fingeringVisible ? fingeringStyle : "off";
  fingeringButtons.forEach((button) => {
    const on = button.dataset.fingering === shown;
    button.classList.toggle("active", on);
    button.setAttribute("aria-pressed", String(on));
  });
  refreshMenuBadges();
}

/** Overlays › Fingering: off, or a style (remembered for next time). */
function setFingering(choice: "off" | FingeringStyle): void {
  if (choice === "off") {
    fingeringVisible = false;
  } else {
    fingeringVisible = true;
    fingeringStyle = choice;
    writePref(PREF_FINGERING_STYLE, choice);
  }
  reflectFingeringButtons();
  applyFingering();
}

// ── File loading ──────────────────────────────────────────────────────────────
/** Whether the file was opened. */
async function uploadFile(file: File): Promise<boolean> {
  const form = new FormData();
  form.append("file", file);

  showLoading(`Parsing ${file.name}…`);
  try {
    const res = await fetch("/api/score/upload", { method: "POST", body: form });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Upload failed: ${err.error}`, err.detail);
      return false;
    }
    const { id, name } = await res.json() as { id: string; name: string };
    showToast("success", "File loaded", name);
    // An upload has no path: always a tab of its own.
    const opened = openScoreTab(tabs, { sessionId: id, path: null, title: name });
    void switchTo({ kind: "score", key: opened.tab.key }, opened.state);
    return true;
  } catch (e) {
    showToast("error", "Upload failed", e instanceof Error ? e.message : String(e));
    return false;
  } finally {
    hideLoading();
  }
}

function loadScore(id: string): void {
  // Back to the synthesizer before the score it belongs to is replaced.
  audioSource.reset();
  scoreHasBackingTrack = false;
  currentScoreId = id;
  currentFileName = null;
  currentScorePath = null;
  refreshEditAffordance();
  trackOrder = null;
  refreshOrderWrite();
  setupsView.reset();
  playersView.reset();
  currentFavoriteTracks = [];
  updateSaveasLinks();
  // Reset repeats state
  repeatsData = null;
  removeRepeatsOverlay();
  repeatsInfo.innerHTML = "";
  expandSeqBtn.style.display = "none";
  sequenceList.style.display = "none";
  sequenceExpanded = false;
  repeatsDivider.style.display = "none";
  repeatsLabel.style.display = "none";
  repeatsJsonBtn.style.display = "none";
  // Reset form state
  formData = null;
  activeFormTrackIdx = 0;
  removeFormOverlay();
  formLegend.style.display = "none";
  formLegend.innerHTML = "";
  formInfo.innerHTML = "";
  formTrackWrap.style.display = "none";
  formDivider.style.display = "none";
  formSidebarLabel.style.display = "none";
  formJsonBtn.style.display = "none";
  // Reset markers state
  markersData = [];
  scoreMood = [];
  markersDivider.style.display = "none";
  markersLabel.style.display = "none";
  markersSearchWrap.style.display = "none";
  markersSearch.value = "";
  markersList.innerHTML = "";
  // Reset section nav
  currentMeasure = 1;
  updateSectionNav();
  // Reset transport until the new score is parsed
  scoreReady = false;
  updateTransportButtons();
  updateScoreStar();
  setTransportPosition(EMPTY_POSITION_TEXT);
  setTransportTime("");
  // A loop range belongs to the previous score; looping/tempo are kept.
  cancelLoopSelection();
  api.playbackRange = null;
  showLoopRange(null);
  loopSetBtn.disabled = true;
  // Reset fingering state
  fingeringData = null;
  fingeringLookup.clear();
  // The colored notes belong to the score being replaced: nothing to undo.
  coloredNotes.clear();
  removeFingeringOverlay();
  findInfo.innerHTML = "";
  findDivider.style.display = "none";
  findLabel.style.display = "none";
  findJsonBtn.style.display = "none";
  const url = new URL(location.href);
  url.searchParams.set("id", id);
  history.replaceState(null, "", url.toString());
  saveasSvgBtn.disabled = true;
  saveasSvgBtn.title = "Render must complete before export";
  api.load(`/api/score/${id}/raw`);
  void refreshScoreMusicBrainz(id, 0);
}

// ── MusicBrainz: the score's cover and details (score bar) ────────────────────
const mbMenu = document.getElementById("mb-menu") as HTMLDetailsElement;
const mbCover = document.getElementById("mb-cover") as HTMLImageElement;
const mbCoverNone = document.getElementById("mb-cover-none")!;
const mbPanel = document.getElementById("mb-panel")!;
/** Who the open score's artist is, for the panel's 📌; null for none. */
let currentScoreArtist: ArtistRef | null = null;
/** Asked again this often while the score's lookup is queued or going… */
const MB_POLL_MS = 3000;
/** …this many times at most (5 minutes). */
const MB_POLL_LIMIT = 100;

/** Show what MusicBrainz knows of the score `id`; ask again while its
 * lookup isn't over and it's still the score shown. */
async function refreshScoreMusicBrainz(id: string, polls: number): Promise<void> {
  let details: FileDetails;
  try {
    const res = await fetch(`/api/score/${id}/musicbrainz`);
    if (!res.ok) return;
    details = await res.json() as FileDetails;
  } catch {
    return;
  }
  if (id !== currentScoreId) return;
  currentScoreFile = details.file ?? null;
  currentScoreArtist = details.artist_ref ?? null;
  showMusicBrainz(detailsView(details));
  if (lookupPending(details) && polls < MB_POLL_LIMIT) {
    setTimeout(() => {
      if (id === currentScoreId) void refreshScoreMusicBrainz(id, polls + 1);
    }, MB_POLL_MS);
  }
}

function showMusicBrainz(view: DetailsView): void {
  const shown = view.sections.length > 0 || view.notice !== null;
  mbMenu.hidden = !shown;
  scoreTitle.classList.toggle("has-details", shown);
  if (!shown) {
    mbMenu.open = false;
    return;
  }
  mbCoverNone.classList.toggle("pending", view.sections.length === 0 && view.notice !== null && view.notice.endsWith("…"));
  if (view.cover) {
    mbCover.src = view.cover;
    mbCover.hidden = false;
    mbCoverNone.hidden = true;
    mbCover.onerror = () => {
      mbCover.hidden = true;
      mbCoverNone.hidden = false;
    };
  } else {
    mbCover.removeAttribute("src");
    mbCover.hidden = true;
    mbCoverNone.hidden = false;
  }
  mbPanel.replaceChildren(...buildMusicBrainzPanel(view));
}

function buildMusicBrainzPanel(view: DetailsView): HTMLElement[] {
  const text = (className: string, content: string, tag = "div"): HTMLElement => {
    const element = document.createElement(tag);
    element.className = className;
    element.textContent = content;
    return element;
  };
  // The artist can be pinned: by the Artist section's name, else (no
  // match) on a line of its own with the name the file gives.
  const artist = userdataAvailable ? currentScoreArtist : null;
  if (view.sections.length === 0) {
    const pin: HTMLElement[] = [];
    if (artist) {
      const line = text("mb-pin-line", "", "div");
      line.append(buildPinButton(artist), document.createTextNode(` ${artist.name}`));
      pin.push(line);
    }
    return [text("mb-notice", view.notice ?? ""), ...pin, ...correctButton(view)];
  }
  const blocks: HTMLElement[] = [];
  const sections = view.sections.map((section) => {
    const block = document.createElement("div");
    block.className = "mb-section";
    const title = text("mb-title", section.title);
    if (section.heading === "Artist" && artist) title.append(buildPinButton(artist));
    block.append(text("mb-heading", section.heading), title);
    if (section.facts.length > 0) block.append(text("mb-facts", section.facts.join(" · ")));
    if (section.genres.length > 0) {
      const genres = document.createElement("div");
      genres.className = "mb-genres";
      for (const genre of section.genres) genres.append(text("mb-genre", genre, "span"));
      if (section.genresFrom) genres.append(text("mb-genres-from", `(${section.genresFrom}'s)`, "span"));
      block.append(genres);
    }
    if (section.links.length > 0) {
      const links = document.createElement("div");
      links.className = "mb-links";
      for (const link of section.links) {
        const anchor = document.createElement("a");
        anchor.href = link.url;
        anchor.target = "_blank";
        anchor.rel = "noopener noreferrer";
        anchor.textContent = link.label;
        links.append(anchor);
      }
      block.append(links);
    }
    return block;
  });
  // The cover beside the first section (the artist).
  const head = document.createElement("div");
  head.className = "mb-head";
  if (view.cover) {
    const image = document.createElement("img");
    image.src = view.cover;
    image.alt = "";
    image.onerror = () => image.remove();
    head.append(image);
  }
  const [first, ...rest] = sections;
  if (first) head.append(first);
  blocks.push(head, ...rest);
  if (view.unsure) blocks.push(text("mb-unsure", "Unsure match: MusicBrainz may mean another song."));
  blocks.push(...correctButton(view));
  return blocks;
}

/** "Not this?" (or "Find it…" when nothing was found), when the score's
 * match can be corrected. */
function correctButton(view: DetailsView): HTMLElement[] {
  if (!view.correctable) return [];
  const button = document.createElement("button");
  button.className = "link-button mb-correct";
  button.textContent = view.sections.length > 0 ? "Not this? Pick the right song…" : "Find it on MusicBrainz…";
  button.addEventListener("click", correctScoreMatch);
  return [button];
}

scoreTitle.addEventListener("click", () => {
  // Where files may be edited the title opens Edit info (the cover still
  // opens MusicBrainz).
  if (canEditScore()) editCurrentScore();
  else if (!mbMenu.hidden) mbMenu.open = !mbMenu.open;
});

// ── MusicBrainz: correcting a match by hand (phase 6) ─────────────────────────
const mbPicker = document.getElementById("mb-picker")!;
const mbPickerFile = document.getElementById("mb-picker-file")!;
const mbPickerSearch = document.getElementById("mb-picker-search") as HTMLFormElement;
const mbPickerArtist = document.getElementById("mb-picker-artist") as HTMLInputElement;
const mbPickerTitle = document.getElementById("mb-picker-title") as HTMLInputElement;
const mbPickerRemote = document.getElementById("mb-picker-remote") as HTMLButtonElement;
const mbPickerInfo = document.getElementById("mb-picker-info")!;
const mbPickerSongs = document.getElementById("mb-picker-songs")!;
const mbPickerAlbumRow = document.getElementById("mb-picker-album-row")!;
const mbPickerAlbum = document.getElementById("mb-picker-album") as HTMLSelectElement;
const mbPickerArtists = document.getElementById("mb-picker-artists") as HTMLDetailsElement;
const mbPickerArtistList = document.getElementById("mb-picker-artist-list")!;
const mbPickerScope = document.getElementById("mb-picker-scope")!;
const mbPickerNone = document.getElementById("mb-picker-none") as HTMLButtonElement;
const mbPickerApply = document.getElementById("mb-picker-apply") as HTMLButtonElement;

/** The open score's file (from its details), for "Not this?". */
let currentScoreFile: FileRef | null = null;
/** A MusicBrainz search slower than this is likely retrying. */
const MB_SLOW_SEARCH_MS = 5000;

interface PickerState {
  file: FileRef;
  /** Called once a choice is written. */
  done: () => void;
  chosen: SongCandidate | null;
  /** The album picked by hand for the chosen song (else its own). */
  album: string | null;
  /** Bumped by each load: a slow answer to an older one is dropped. */
  seq: number;
}
let picker: PickerState | null = null;

function openPicker(file: FileRef, done: () => void): void {
  picker = { file, done, chosen: null, album: null, seq: 0 };
  mbPickerFile.textContent = [file.title?.trim() || fileName(file.path), file.artist?.trim(), file.album?.trim()]
    .filter(Boolean)
    .join(" — ");
  mbPickerFile.title = displayPath(file.path);
  mbPickerArtist.value = file.artist ?? "";
  mbPickerTitle.value = file.title ?? "";
  mbPickerArtists.open = false;
  mbPickerSongs.replaceChildren();
  mbPickerArtistList.replaceChildren();
  mbPickerScope.textContent = "";
  mbPicker.classList.add("visible");
  void loadCandidates(false);
}

function closePicker(): void {
  mbPicker.classList.remove("visible");
  picker = null;
}

/** The candidates: the database's, and MusicBrainz's with `remote`. */
async function loadCandidates(remote: boolean): Promise<void> {
  if (!picker) return;
  const state = picker;
  const seq = ++state.seq;
  mbPickerInfo.textContent = remote ? "Asking MusicBrainz…" : "Looking in the database…";
  mbPickerRemote.disabled = true;
  // A busy MusicBrainz is asked again for up to two minutes: say so.
  const slow = remote
    ? setTimeout(() => {
      if (seq === state.seq) mbPickerInfo.textContent = "Still asking: MusicBrainz is busy and asked again (up to two minutes)…";
    }, MB_SLOW_SEARCH_MS)
    : null;
  try {
    const query = candidatesQuery(state.file, { artist: mbPickerArtist.value, title: mbPickerTitle.value }, remote);
    const res = await fetch(`/api/musicbrainz/candidates?${query}`);
    if (seq !== state.seq || picker !== state) return;
    if (!res.ok) {
      // The list shown (and the song chosen in it) stays.
      const err = await parseApiError(res);
      mbPickerInfo.textContent = err.detail || err.error;
      return;
    }
    const found = await res.json() as Candidates;
    state.chosen = null;
    renderChosen();
    renderCandidates(found);
  } catch (e) {
    if (seq === state.seq) mbPickerInfo.textContent = e instanceof Error ? e.message : String(e);
  } finally {
    if (slow !== null) clearTimeout(slow);
    if (seq === state.seq) mbPickerRemote.disabled = false;
  }
}

function renderCandidates(found: Candidates): void {
  const { songs } = found;
  if (songs.length === 0) {
    mbPickerInfo.textContent = found.searched
      ? "MusicBrainz found no such song."
      : "No song with this title in the database: search MusicBrainz.";
  } else {
    mbPickerInfo.textContent = found.searched ? "" : "From the database; search MusicBrainz for more.";
  }
  mbPickerSongs.replaceChildren(...songs.map(buildSongChoice));
  mbPickerArtistList.replaceChildren(...found.artists.map((artist) => buildArtistChoice(artist, found.current_artist)));
  mbPickerArtists.hidden = found.artists.length === 0;
  mbPickerScope.textContent = scopeLabel(found.same_files);
  const current = songs.find((song) => song.current);
  if (current) chooseSong(current);
}

function buildSongChoice(song: SongCandidate): HTMLLabelElement {
  const label = document.createElement("label");
  label.className = "mb-choice";
  label.classList.toggle("current", song.current);
  const radio = document.createElement("input");
  radio.type = "radio";
  radio.name = "mb-song";
  radio.value = song.mbid;
  radio.addEventListener("change", () => chooseSong(song));
  const text = document.createElement("span");
  text.className = "mb-choice-text";
  const title = document.createElement("span");
  title.className = "mb-choice-title";
  title.textContent = song.current ? `${song.title} (now)` : song.title;
  const facts = document.createElement("span");
  facts.className = "mb-choice-facts";
  facts.textContent = songFacts(song);
  text.append(title, facts);
  const sure = document.createElement("span");
  sure.className = "mb-choice-confidence";
  sure.textContent = confidenceLabel(song.confidence);
  sure.title = "How sure it is this file's song";
  label.append(radio, text, sure);
  return label;
}

function buildArtistChoice(artist: ArtistBrief, current: string | null): HTMLDivElement {
  const row = document.createElement("div");
  row.className = "mb-choice";
  const text = document.createElement("span");
  text.className = "mb-choice-text";
  const name = document.createElement("span");
  name.className = "mb-choice-title";
  name.textContent = artist.mbid === current ? `${artist.name} (now)` : artist.name;
  const facts = document.createElement("span");
  facts.className = "mb-choice-facts";
  facts.textContent = artistFacts(artist, countryFlag);
  text.append(name, facts);
  const use = document.createElement("button");
  use.className = "secondary";
  use.textContent = "Use this artist";
  use.addEventListener("click", () => void applyPicker({ kind: "artist", artist: artist.mbid }));
  row.append(text, use);
  return row;
}

function chooseSong(song: SongCandidate): void {
  if (!picker) return;
  picker.chosen = song;
  picker.album = null;
  for (const radio of mbPickerSongs.querySelectorAll<HTMLInputElement>("input[type=radio]")) {
    radio.checked = radio.value === song.mbid;
  }
  renderChosen();
  void loadArtistAlbums(song);
}

function renderChosen(): void {
  const song = picker?.chosen ?? null;
  mbPickerApply.disabled = !song;
  if (song) fillAlbums(song, []);
  else mbPickerAlbumRow.hidden = true;
}

/** The albums the chosen song can be put on (its own first). */
function fillAlbums(song: SongCandidate, artistAlbums: AlbumBrief[]): void {
  const choices = albumChoices(song, artistAlbums);
  mbPickerAlbumRow.hidden = choices.length === 0;
  mbPickerAlbum.replaceChildren(...choices.map((album) => new Option(albumLabel(album), album.mbid)));
  const wanted = picker?.album ?? song.album?.mbid ?? "";
  mbPickerAlbum.value = choices.some((album) => album.mbid === wanted) ? wanted : (choices[0]?.mbid ?? "");
}

async function loadArtistAlbums(song: SongCandidate): Promise<void> {
  try {
    const res = await fetch(`/api/musicbrainz/albums?${new URLSearchParams({ artist: song.artist_mbid })}`);
    if (!res.ok || picker?.chosen !== song) return;
    fillAlbums(song, await res.json() as AlbumBrief[]);
  } catch {
    // The song's own albums are still offered.
  }
}

/** Write a choice for `file` (and the files with its metadata); how many
 * files it was written for, `null` when it failed (said in a toast). */
async function submitChoice(file: FileRef, choice: Choice): Promise<number | null> {
  try {
    const res = await fetch("/api/musicbrainz/choose", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ file, choice }),
    });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", err.error, err.detail);
      return null;
    }
    const { files } = await res.json() as { files: number };
    showToast("info", files === 1 ? "Match saved" : `Match saved for ${formatCount(files)} files`);
    return files;
  } catch (e) {
    showToast("error", "MusicBrainz", e instanceof Error ? e.message : String(e));
    return null;
  }
}

async function applyPicker(choice: Choice): Promise<void> {
  if (!picker) return;
  const state = picker;
  mbPickerApply.disabled = true;
  mbPickerNone.disabled = true;
  mbPickerInfo.textContent = choice.kind === "none" ? "Saving…" : "Saving (fetching the details MusicBrainz has)…";
  const files = await submitChoice(state.file, choice);
  mbPickerNone.disabled = false;
  if (files === null) {
    mbPickerInfo.textContent = "";
    renderChosen();
    return;
  }
  if (picker === state) closePicker();
  state.done();
}

mbPickerSearch.addEventListener("submit", (event) => {
  event.preventDefault();
  void loadCandidates(true);
});
mbPickerAlbum.addEventListener("change", () => {
  if (picker) picker.album = mbPickerAlbum.value || null;
});
mbPickerApply.addEventListener("click", () => {
  const song = picker?.chosen;
  if (song) void applyPicker({ kind: "song", song: song.mbid, album: mbPickerAlbum.value || null });
});
mbPickerNone.addEventListener("click", () => void applyPicker({ kind: "none" }));
document.getElementById("mb-picker-close")!.addEventListener("click", closePicker);
document.getElementById("mb-picker-cancel")!.addEventListener("click", closePicker);
mbPicker.addEventListener("mousedown", (event) => {
  if (event.target === mbPicker) closePicker();
});

/** "Not this?" on the open score's popover. */
function correctScoreMatch(): void {
  if (!currentScoreFile) return;
  mbMenu.open = false;
  const scoreId = currentScoreId;
  openPicker(currentScoreFile, () => {
    if (scoreId && scoreId === currentScoreId) void refreshScoreMusicBrainz(scoreId, 0);
    void refreshReviewCount();
  });
}

// The Review page: unsure matches, least sure first.
const reviewNav = document.getElementById("review-nav")!;
const reviewCount = document.getElementById("review-count")!;
const reviewInfo = document.getElementById("review-info")!;
const reviewList = document.getElementById("review-list")!;
const reviewMore = document.getElementById("review-more") as HTMLButtonElement;
const musicBrainzReview = document.getElementById("musicbrainz-review") as HTMLButtonElement;
let reviewRows: UnsureRow[] = [];
let reviewTotal = 0;
let reviewSeq = 0;

function showReviewCount(total: number): void {
  // Kept while shown, so a page emptied by the last choice stays.
  reviewNav.hidden = total === 0 && !reviewNav.classList.contains("active");
  reviewCount.textContent = total > 0 ? formatCount(total) : "";
  musicBrainzReview.hidden = total === 0;
  musicBrainzReview.textContent = `${reviewCountLabel(total)} ›`;
}

async function refreshReviewCount(): Promise<void> {
  try {
    const res = await fetch("/api/musicbrainz/status");
    if (!res.ok) return;
    const status = await res.json() as MusicBrainzStatus;
    showReviewCount(status.enabled ? status.unsure : 0);
  } catch {
    // The count is a convenience.
  }
}

async function loadReview(append: boolean): Promise<void> {
  const seq = ++reviewSeq;
  const offset = append ? reviewRows.length : 0;
  if (!append) reviewInfo.textContent = "Loading…";
  try {
    const res = await fetch(`/api/musicbrainz/unsure?${new URLSearchParams({ offset: String(offset), limit: String(REVIEW_PAGE_SIZE) })}`);
    if (seq !== reviewSeq) return;
    if (!res.ok) {
      const err = await parseApiError(res);
      reviewInfo.textContent = err.error;
      reviewList.replaceChildren();
      reviewMore.hidden = true;
      return;
    }
    const page = await res.json() as UnsurePage;
    reviewRows = append ? [...reviewRows, ...page.rows] : page.rows;
    reviewTotal = page.total;
    renderReview();
    showReviewCount(page.total);
  } catch (e) {
    if (seq === reviewSeq) reviewInfo.textContent = e instanceof Error ? e.message : String(e);
  }
}

function renderReview(): void {
  reviewList.replaceChildren(...reviewRows.map(buildReviewRow));
  if (reviewRows.length === 0) renderSavedEmpty(reviewList, "Nothing to review: every match is sure or was chosen by hand.");
  reviewInfo.textContent = reviewTotal > 0 ? reviewCountLabel(reviewTotal) : "";
  reviewMore.hidden = reviewRows.length >= reviewTotal;
}

function buildReviewRow(row: UnsureRow): HTMLDivElement {
  const wrapper = document.createElement("div");
  wrapper.className = "saved-row review-row";
  wrapper.append(rowCover(row.cover));
  const open = document.createElement("button");
  open.className = "saved-open";
  open.title = displayPath(row.file.path);
  const title = document.createElement("span");
  title.textContent = row.file_title;
  const matched = document.createElement("span");
  matched.className = "saved-sub review-match";
  matched.textContent = `→ ${unsureMatchLine(row)} · ${confidenceLabel(row.confidence)}`;
  const where = document.createElement("span");
  where.className = "saved-sub";
  where.textContent = unsureFileLine(row);
  open.append(title, matched, where);
  open.addEventListener("click", () => void openFilePath(row.file.path));
  wrapper.append(
    open,
    savedAction("Confirm", "The match is right", () => void reviewChoice(row, { kind: "confirm" })),
    savedAction("Not this…", "Pick the right song", () => openPicker(row.file, () => void loadReview(false))),
    savedAction("No match", "Not on MusicBrainz: never looked up again", () => void reviewChoice(row, { kind: "none" })),
  );
  return wrapper;
}

async function reviewChoice(row: UnsureRow, choice: Choice): Promise<void> {
  if ((await submitChoice(row.file, choice)) !== null) await loadReview(false);
}

reviewMore.addEventListener("click", () => void loadReview(true));
musicBrainzReview.addEventListener("click", () => {
  closeSettings();
  void switchTo(LIBRARY);
  showPanel(libraryPage, "review");
  void loadReview(false);
});
void refreshReviewCount();

/** A row's cover thumbnail, or an empty box of the same size. */
function rowCover(cover: string | undefined): HTMLElement {
  if (!cover) {
    const empty = document.createElement("span");
    empty.className = "row-cover";
    empty.setAttribute("aria-hidden", "true");
    return empty;
  }
  const image = document.createElement("img");
  image.className = "row-cover";
  image.loading = "lazy";
  image.decoding = "async";
  image.alt = "";
  image.src = coverUrl(cover);
  image.onerror = () => {
    const empty = rowCover(undefined);
    image.replaceWith(empty);
  };
  return image;
}

// ── Transpose (view only) ─────────────────────────────────────────────────────
// Every pitched track of the loaded model moves by the same semitones, sound
// included (the MIDI is generated from it), drums never; a stringed track
// keeps its tab shapes by moving its capo or tuning (transpose.ts). The file
// never changes; each tab keeps its own transposition (its view).
const transposeGroup = document.getElementById("transpose-group")!;
const transposeValue = document.getElementById("transpose-value") as HTMLButtonElement;
const transposeHint = document.getElementById("transpose-hint")!;

/** The semitones the shown score is transposed by. */
let transposeSemitones = 0;

/** What a staff's pitches are in the file, kept before the first change. */
interface StaffOriginal {
  pitch: StaffPitch;
  tuningName: string;
  /** Each bar's key signature (fifths). */
  keys: number[];
}
const staffOriginals = new WeakMap<alphaTab.model.Staff, StaffOriginal>();

function originalOf(staff: alphaTab.model.Staff): StaffOriginal {
  let original = staffOriginals.get(staff);
  if (!original) {
    original = {
      pitch: {
        capo: staff.capo,
        tuning: [...staff.stringTuning.tunings],
        transpositionPitch: staff.transpositionPitch,
        percussion: staff.isPercussion,
      },
      tuningName: staff.stringTuning.name,
      keys: staff.bars.map((bar) => bar.keySignature as number),
    };
    staffOriginals.set(staff, original);
  }
  return original;
}

/** Put every staff of `score` `semitones` away from the file's pitches. */
function transposeScore(score: alphaTab.model.Score, semitones: number): void {
  for (const track of score.tracks) {
    for (const staff of track.staves) {
      const original = originalOf(staff);
      if (original.pitch.percussion) continue;
      const moved = transposeStaff(original.pitch, semitones);
      staff.capo = moved.capo;
      staff.transpositionPitch = moved.transpositionPitch;
      if (original.pitch.tuning.length > 0) {
        staff.stringTuning.tunings = moved.tuning;
        // A retuned guitar isn't "Standard" any more.
        const retuned = moved.tuning[0] !== original.pitch.tuning[0];
        staff.stringTuning.name = retuned ? "" : original.tuningName;
      }
      staff.bars.forEach((bar, index) => {
        bar.keySignature = transposeKeySignature(original.keys[index] ?? 0, semitones) as alphaTab.model.KeySignature;
      });
    }
  }
}

/** The score bar's control: the semitones, and how to keep the tab's
 * shapes on the first shown track written as tab (a Guitar Pro piano has a
 * tuning too, but no tab to keep). */
function showTranspose(): void {
  const stringed = api.tracks.find((track) => {
    const staff = track.staves[0];
    return !track.isPercussion && staff !== undefined && staff.tuning.length > 0 && staff.showTablature;
  });
  const hint = stringed?.staves[0] ? shapeHint(originalOf(stringed.staves[0]).pitch, transposeSemitones) : "";
  transposeValue.textContent = `Key ${transposeLabel(transposeSemitones)}`;
  transposeValue.title = `${transposeTitle(transposeSemitones, hint)}${transposeSemitones !== 0 ? " Click: back to as written." : ""}`;
  transposeGroup.classList.toggle("active", transposeSemitones !== 0);
  transposeHint.textContent = hint;
  transposeHint.hidden = hint === "";
  audioSource.refresh();
}

/** Transpose the loaded score to `semitones` (re-rendered, its MIDI made
 * again, the instrument redrawn). */
function setTranspose(semitones: number): void {
  const next = clampTranspose(semitones);
  if (next === transposeSemitones || refusedWhileEditing()) return;
  transposeSemitones = next;
  const score = api.score;
  if (score && scoreReady) {
    transposeScore(score, next);
    // Chord names are the sounding chords: named again in the new key.
    applyChords(score);
    scalesView.notesChanged(false);
    api.render();
    tickCacheStale = true;
    api.loadMidiForScore();
    instrumentScoreChanged(score);
  }
  showTranspose();
}

document.getElementById("transpose-down")!.addEventListener("click", () => setTranspose(transposeSemitones - 1));
document.getElementById("transpose-up")!.addEventListener("click", () => setTranspose(transposeSemitones + 1));
transposeValue.addEventListener("click", () => setTranspose(0));
// A newly loaded model starts as written: put the tab's transposition on it
// before it's rendered and its MIDI made (registered before the handlers
// that read its tracks).
api.scoreLoaded.on((score) => {
  if (transposeSemitones !== 0) transposeScore(score, transposeSemitones);
  showTranspose();
});
// Then the tab's chord alternatives (after the transposition, before the
// chord overlay names the chords; the block is below).
api.scoreLoaded.on((score) => chordPicksLoaded(score));

// ── Chords overlay (Overlays › Chords) ────────────────────────────────────────
// The chords each pitched track's notes make, struck together or as an
// arpeggio (chords.ts), put on the loaded model as alphaTab chords: names
// above the staff, with a diagram ("in score") as Settings › Score & tabs ›
// Chords says for each chord group (chordRules). The file's own chord
// symbols are hidden meanwhile and come back with Off. Names are the
// sounding chords (a transposition moves them, and the rules follow the
// name); diagrams are the shapes.
const PREF_CHORDS = "chordsMode";
const PREF_CHORD_RULES = "chordRules";
const chordsButtons = document.querySelectorAll<HTMLButtonElement>(".chords-btn");
let chordsMode: ChordsMode = parseChordsMode(readPref(PREF_CHORDS));
let chordRules: ChordRules = parseChordRules(readPref(PREF_CHORD_RULES));

/** What the file had: each staff's chords, the beats naming one, and
 * where alphaTab shows diagrams. */
interface ChordsOriginal {
  staves: Array<[alphaTab.model.Staff, Map<string, alphaTab.model.Chord> | null]>;
  beats: Array<[alphaTab.model.Beat, string]>;
  onTop: boolean;
  inScore: boolean;
}
const chordsOriginals = new WeakMap<alphaTab.model.Score, ChordsOriginal>();
/** The beats each detected chord's notes are on, by its chord id (for
 * its alternatives). */
const detectedChordBeats = new Map<string, alphaTab.model.Beat[]>();

function everyBeat(staff: alphaTab.model.Staff): alphaTab.model.Beat[] {
  return staff.bars.flatMap((bar) => bar.voices.flatMap((voice) => voice.beats));
}

function chordsOriginalOf(score: alphaTab.model.Score): ChordsOriginal {
  let original = chordsOriginals.get(score);
  if (!original) {
    const staves = score.tracks.flatMap((track) => track.staves);
    original = {
      staves: staves.map((staff) => [staff, staff.chords ? new Map(staff.chords) : null]),
      beats: staves.flatMap((staff) =>
        everyBeat(staff).flatMap((beat): Array<[alphaTab.model.Beat, string]> => (beat.chordId ? [[beat, beat.chordId]] : [])),
      ),
      onTop: score.stylesheet.globalDisplayChordDiagramsOnTop,
      inScore: score.stylesheet.globalDisplayChordDiagramsInScore,
    };
    chordsOriginals.set(score, original);
  }
  return original;
}

/** Bar `index` of `track` for the detection (all its staves), and the beat
 * starting at each onset (the first staff's first), to hang a chord on. */
function chordBarOf(
  track: alphaTab.model.Track,
  index: number,
): { bar: ChordBar; beats: Map<number, alphaTab.model.Beat>; beatOf: Map<ChordNote, alphaTab.model.Beat> } {
  const masterBar = track.score.masterBars[index];
  const notes: ChordNote[] = [];
  const beats = new Map<number, alphaTab.model.Beat>();
  const beatOf = new Map<ChordNote, alphaTab.model.Beat>();
  for (const staff of track.staves) {
    const tab = staff.tuning.length > 0;
    for (const voice of staff.bars[index]?.voices ?? []) {
      for (const beat of voice.beats) {
        if (beat.isRest || beat.graceType !== alphaTab.model.GraceType.None) continue;
        for (const note of beat.notes) {
          // A tied note was struck before; a dead note has no pitch.
          if (note.isDead || note.isTieDestination) continue;
          const chordNote = { pitch: note.realValue, onset: beat.playbackStart, string: tab ? note.string : null, fret: tab ? note.fret : null };
          notes.push(chordNote);
          beatOf.set(chordNote, beat);
          if (!beats.has(beat.playbackStart)) beats.set(beat.playbackStart, beat);
        }
      }
    }
  }
  const key = track.staves[0]?.bars[index]?.keySignature ?? 0;
  return {
    bar: {
      length: masterBar.calculateDuration(),
      beat: beatTicks(masterBar.timeSignatureNumerator, masterBar.timeSignatureDenominator),
      notes,
      flats: key < 0,
    },
    beats,
    beatOf,
  };
}

/** Put the file's chords back, then (unless Off) the detected ones instead. */
function applyChords(score: alphaTab.model.Score): void {
  const original = chordsOriginalOf(score);
  detectedChordBeats.clear();
  for (const [staff, chords] of original.staves) {
    staff.chords = chords ? new Map(chords) : null;
    for (const beat of everyBeat(staff)) beat.chordId = null;
  }
  for (const [beat, chordId] of original.beats) beat.chordId = chordId;
  score.stylesheet.globalDisplayChordDiagramsOnTop = original.onTop;
  score.stylesheet.globalDisplayChordDiagramsInScore = original.inScore;
  if (chordsMode === "off") {
    applyPendingChords(score);
    return;
  }

  // Detected only: the file's chords stay hidden (their list on top too).
  for (const [beat] of original.beats) beat.chordId = null;
  score.stylesheet.globalDisplayChordDiagramsOnTop = false;
  // Diagrams in the score only when one is drawn: the flag makes alphaTab
  // keep their height above every staff showing a chord.
  let anyDiagram = false;
  let next = 0;
  for (const track of score.tracks) {
    if (track.staves.every((staff) => staff.isPercussion)) continue;
    const bars = score.masterBars.map((_, index) => chordBarOf(track, index));
    detectTrack(bars.map(({ bar }) => bar)).forEach((found, index) => {
      for (const detected of found) {
        const beat = bars[index].beats.get(detected.onset);
        if (!beat) continue;
        const display = chordDisplayOf(detected.chord, chordRules);
        if (display === "off") continue;
        const staff = beat.voice.bar.staff;
        const chord = new alphaTab.model.Chord();
        chord.name = detected.chord.name;
        chord.showName = true;
        chord.showFingering = false;
        // A shape only for a track shown as tab; others show the name.
        const diagram =
          staff.showTablature && showsDiagram(detected.chord, display) ? chordDiagram(detected.notes, staff.tuning.length) : null;
        chord.showDiagram = diagram !== null;
        anyDiagram ||= diagram !== null;
        chord.strings = diagram?.strings ?? [];
        chord.firstFret = diagram?.firstFret ?? 1;
        const chordId = `detected-${next++}`;
        staff.addChord(chordId, chord);
        beat.chordId = chordId;
        const chordBeats = new Set(detected.notes.flatMap((note) => bars[index].beatOf.get(note) ?? []));
        detectedChordBeats.set(chordId, [...chordBeats]);
      }
    });
  }
  score.stylesheet.globalDisplayChordDiagramsInScore = anyDiagram;
  applyPendingChords(score);
}

// ── Chords written into the file (22.6) ───────────────────────────────────────
// A track's menu › "Remove chords from file…" (22.6a) and, with Overlays ›
// Chords on and no transposition, "Save detected chords into the file…"
// (22.6b: they replace the track's own, with the diagrams the overlay
// draws); a right-click on a beat › "Chord…" (22.6c) sets or removes one by
// hand: the edit waits in the tab, shown at once, until "Save chords (n)".
// Not for MuseScore files (written without chord symbols).

/** Hand edits waiting, by session. */
const pendingChordsBySession = new Map<string, PendingChords>();

function pendingChords(): PendingChords | null {
  const id = currentScoreId;
  if (!id) return null;
  let pending = pendingChordsBySession.get(id);
  if (!pending) {
    pending = new PendingChords();
    pendingChordsBySession.set(id, pending);
  }
  return pending;
}

/** The beat a chord change is on, in the loaded model (first staff). */
function modelBeatAt(score: alphaTab.model.Score, at: ChordBeat): alphaTab.model.Beat | undefined {
  return score.tracks[at.track]?.staves[0]?.bars[at.bar]?.voices[at.voice]?.beats.find(
    (beat) => !beat.isEmpty && beat.playbackStart === at.onset,
  );
}

/** Show the hand edits waiting on top of what the score shows. */
function applyPendingChords(score: alphaTab.model.Score): void {
  const pending = currentScoreId ? pendingChordsBySession.get(currentScoreId) : undefined;
  let next = 0;
  for (const change of pending?.changes() ?? []) {
    const beat = modelBeatAt(score, change);
    if (!beat) continue;
    if (change.chord === null) {
      beat.chordId = null;
      continue;
    }
    const staff = beat.voice.bar.staff;
    const chord = new alphaTab.model.Chord();
    chord.name = change.chord.name;
    chord.showName = true;
    chord.showFingering = false;
    const diagram = staff.showTablature ? change.chord.diagram : undefined;
    chord.showDiagram = diagram !== undefined;
    chord.strings = diagram?.frets ?? [];
    chord.firstFret = diagram?.first_fret ?? 1;
    // The overlay draws its diagrams in the score: one set by hand joins
    // them. Off, the file's own setting stays (on top, or in the score).
    if (diagram && chordsMode === "on") score.stylesheet.globalDisplayChordDiagramsInScore = true;
    const chordId = `pending-${next++}`;
    staff.addChord(chordId, chord);
    beat.chordId = chordId;
  }
  refreshChordEditsBar();
}

/** The open file may get chords written into it. */
function canEditChords(): boolean {
  return scoreReady && canEditScore() && canWriteChords(currentFileName);
}

/** A chord may be set by hand on `beat`: the first staff of a pitched
 * track, the tab not transposed (shown names would be sounding ones). */
function canEditChordAt(beat: alphaTab.model.Beat): boolean {
  const staff = beat.voice.bar.staff;
  return canEditChords() && transposeSemitones === 0 && staff.index === 0 && !staff.isPercussion && !beat.isEmpty;
}

function chordBeatOf(beat: alphaTab.model.Beat): ChordBeat {
  return { track: beat.voice.bar.staff.track.index, bar: beat.voice.bar.index, voice: beat.voice.index, onset: beat.playbackStart };
}

/** The file's own chord name on `beat`, if any. */
function fileChordOn(score: alphaTab.model.Score, beat: alphaTab.model.Beat): string | null {
  const original = chordsOriginalOf(score);
  const chordId = original.beats.find(([other]) => other === beat)?.[1];
  if (chordId === undefined) return null;
  const chords = original.staves.find(([staff]) => staff === beat.voice.bar.staff)?.[1];
  return chords?.get(chordId)?.name ?? null;
}

/** Whether track `index` has chords of its own in the file. */
function hasFileChords(score: alphaTab.model.Score, index: number): boolean {
  return chordsOriginalOf(score).beats.some(([beat]) => beat.voice.bar.staff.track.index === index);
}

/** The detected chords the overlay shows on track `index` (first staff),
 * as changes with the diagram it draws. */
function detectedChanges(score: alphaTab.model.Score, index: number): ChordChange[] {
  const staff = score.tracks[index]?.staves[0];
  if (!staff) return [];
  return everyBeat(staff).flatMap((beat): ChordChange[] => {
    const chordId = beat.chordId;
    if (!chordId?.startsWith("detected-")) return [];
    const chord = staff.chords?.get(chordId);
    if (!chord) return [];
    const diagram = chord.showDiagram && chord.strings.length > 0 ? { frets: [...chord.strings], first_fret: chord.firstFret } : undefined;
    return [{ ...chordBeatOf(beat), chord: diagram ? { name: chord.name, diagram } : { name: chord.name } }];
  });
}

/** A track's menu items for its chords. */
function chordMenuItems(index: number): TrackMenuItem[] {
  const score = api.score;
  const track = score?.tracks[index];
  if (!score || !track || !canEditChords() || track.staves.every((staff) => staff.isPercussion)) return [];
  const name = track.name.trim() || t("setups.track", { number: index + 1 });
  const items: TrackMenuItem[] = [];
  if (chordsMode === "on" && transposeSemitones === 0 && detectedChanges(score, index).length > 0) {
    items.push({
      label: t("trackMenu.saveDetectedChords"),
      run: () => chordEditView.save({ clear: [index], changes: detectedChanges(score, index) }, t("chordEdit.confirm.detected", { name })),
    });
  }
  if (hasFileChords(score, index)) {
    items.push({
      label: t("trackMenu.removeChords"),
      run: () => chordEditView.save({ clear: [index], changes: [] }, t("chordEdit.confirm.remove", { name })),
    });
  }
  return items;
}

/** Open the chord editor on `beat`. */
function openChordEditor(beat: alphaTab.model.Beat): void {
  const score = api.score;
  const pending = pendingChords();
  if (!score || !pending || !canEditChordAt(beat)) return;
  const at = chordBeatOf(beat);
  const staff = beat.voice.bar.staff;
  const waiting = pending.get(at);
  const fileChord = fileChordOn(score, beat);
  const detected = detectBar(chordBarOf(staff.track, at.bar).bar).find((found) => found.onset === at.onset)?.chord.name;
  // The notes struck at the beat's start on this staff, every voice.
  const notes: ChordNote[] = (staff.bars[at.bar]?.voices ?? []).flatMap((voice) =>
    voice.beats
      .filter((other) => other.playbackStart === at.onset && !other.isRest)
      .flatMap((other) =>
        other.notes
          .filter((note) => !note.isDead)
          .map((note) => ({ pitch: note.realValue, onset: at.onset, string: note.string, fret: note.fret }))
      )
  );
  const shape = staff.showTablature && staff.tuning.length > 0 ? chordDiagram(notes, staff.tuning.length) : null;
  chordEditView.editBeat({
    beat: at,
    where: t("chordEdit.where", { name: staff.track.name.trim() || t("setups.track", { number: at.track + 1 }), bar: at.bar + 1 }),
    current: waiting ? waiting.chord?.name ?? null : fileChord,
    fileChord: fileChord !== null,
    pending: waiting !== undefined,
    suggestions: [detected, fileChord].filter((name): name is string => !!name),
    diagram: shape ? { frets: shape.strings, first_fret: shape.firstFret } : null,
  });
}

/** Show "Save chords (n)" while hand edits wait and the file may take them. */
function refreshChordEditsBar(): void {
  const bar = document.getElementById("chord-edits-bar");
  if (!bar) return;
  const count = currentScoreId ? pendingChordsBySession.get(currentScoreId)?.count ?? 0 : 0;
  bar.hidden = count === 0 || !canEditChords();
  const label = document.getElementById("chord-edits-label");
  if (label) label.textContent = t("chordEdit.save", { count });
}

function redrawChords(): void {
  const score = api.score;
  if (!score || !scoreReady) return;
  applyChords(score);
  api.render();
  trackMenu.refresh();
}

/** New rules from Settings: kept, and shown on the score now. */
function setChordRules(rules: ChordRules): void {
  chordRules = rules;
  writePref(PREF_CHORD_RULES, serializeChordRules(rules));
  if (chordsMode !== "off" && api.score && scoreReady) applyChords(api.score);
}

function showChordsMode(): void {
  chordsButtons.forEach((button) => {
    const on = button.dataset.chords === chordsMode;
    button.classList.toggle("active", on);
    button.setAttribute("aria-pressed", String(on));
  });
  refreshMenuBadges();
}

chordsButtons.forEach((button) => {
  button.addEventListener("click", () => {
    const mode = parseChordsMode(button.dataset.chords ?? null);
    if (mode === chordsMode) return;
    chordsMode = mode;
    writePref(PREF_CHORDS, mode);
    showChordsMode();
    if (api.score && scoreReady) {
      applyChords(api.score);
      api.render();
      // "Save detected chords…" comes and goes with the overlay.
      trackMenu.refresh();
    }
  });
});
showChordsMode();
// After the transposition (the chords are named from the sounding notes).
api.scoreLoaded.on((score) => {
  applyChords(score);
});
// The scales too (and after the chords played otherwise).
api.scoreLoaded.on(() => scalesView.notesChanged(false));

// ── Chord alternatives (19.2) ─────────────────────────────────────────────────
// Click a chord name above the staff (the detected ones of Overlays ›
// Chords, or the file's own): a popover lists other ways to play it, ranked
// by the server's effort model (`POST /api/chords/alternatives`). Picking
// one rewrites those beats on the loaded model (chordRewrite.ts), view
// only, kept per tab like the transposition; the chord and fingering
// overlays and the sound follow.
const chordsWrittenBtn = document.getElementById("chords-written") as HTMLButtonElement;
const chordPopover = document.createElement("div");
chordPopover.className = "chord-popover";
chordPopover.setAttribute("role", "dialog");
chordPopover.hidden = true;
document.body.appendChild(chordPopover);

/** The alternatives picked on the shown score (the tab's). */
let chordPicks: ChordPick[] = [];
let chordRewriter = new ChordRewriter();
/** Picked fingers by track, bar (1-based), onset, string and fret: what
 * the instrument view colors (its notes aren't alphaTab's). */
let pickedFingers = new Map<string, number>();

interface OpenChord {
  name: string;
  /** 1-based. */
  bar: number;
  staff: alphaTab.model.Staff;
  /** In time order. */
  beats: alphaTab.model.Beat[];
  /** Each beat's struck notes as written. */
  written: ChordBeats;
  /** The notes as the request listed them. */
  asked: AlternativesRequest["notes"];
  block: boolean;
  state: PopoverState;
  x: number;
  y: number;
}
let openChord: OpenChord | null = null;

function pickedFingerKey(track: number, bar: number, onset: number | null, string: number, fret: number): string {
  return `${track}/${bar}/${onset}/${string}/${fret}`;
}

/** The picks on `score`'s model, from the file's notes. */
function putChordPicks(score: alphaTab.model.Score): void {
  chordRewriter.restoreAll();
  pickedFingers = new Map();
  for (const pick of chordPicks) {
    for (const rewrite of pick.beats) {
      const beat = beatAt(score, rewrite.at);
      const strings = beat?.voice.bar.staff.tuning.length ?? 0;
      if (!beat || rewrite.notes.some((note) => note.string > strings)) continue;
      chordRewriter.rewrite(beat, rewrite.notes);
      for (const note of rewrite.notes) {
        pickedFingers.set(pickedFingerKey(rewrite.at.track, rewrite.at.bar + 1, beatOnset(beat), note.string, note.fret), note.finger);
      }
    }
  }
}

function chordPicksLoaded(score: alphaTab.model.Score): void {
  closeChordPopover();
  chordRewriter = new ChordRewriter();
  // The tab's bass removals first (on the notes as written), then its
  // chord picks on top: they were picked on the notes left.
  bassRemover = new BassRemover();
  for (const removal of bassRemovals) bassRemover.apply(score, removal);
  putChordPicks(score);
  showChordsWritten();
  showBassBack();
}

function showChordsWritten(): void {
  chordsWrittenBtn.hidden = chordPicks.length === 0;
  chordsWrittenBtn.textContent = t("chordAlt.restoreAll", { count: chordPicks.length });
}

/** The finger shown for `note`: an alternative's when it was picked, else
 * the fingering analysis's. */
function noteFinger(note: alphaTab.model.Note, track: number, measure: number): { finger: number; role: string } | undefined {
  const picked = chordRewriter.fingerOf(note);
  if (picked !== undefined) return picked > 0 ? { finger: picked, role: "single" } : undefined;
  return findAssignment(fingeringLookup, track, measure, beatOnset(note.beat), note.string, note.fret);
}

/** Play the score with `next` picked: re-rendered, its MIDI made again,
 * the overlays and the instrument view following. */
function setChordPicks(next: ChordPick[]): void {
  if (next.length > 0 && refusedWhileEditing()) return;
  chordPicks = next;
  const score = api.score;
  if (score && scoreReady) notesChanged(score, () => putChordPicks(score));
  showChordsWritten();
}

/** Change the loaded model's notes with `change`, then draw and play it
 * again, the overlays and the instrument view following. */
function notesChanged(score: alphaTab.model.Score, change: () => void): void {
  const colored = uncolorFingeringNotes();
  change();
  if (colored) colorFingeringNotes();
  applyChords(score);
  scalesView.notesChanged(false);
  api.render();
  tickCacheStale = true;
  api.loadMidiForScore();
  instrumentScoreChanged(score);
}

// ── Remove bass from the selected bars (Part 20.4) ───────────────────────────
// Selection menu › Remove bass: notes taken off the model (bassRemoval.ts),
// view only, kept per tab like the chord picks; "↺ Bass back" puts them all
// back.

const bassBackBtn = document.getElementById("bass-back") as HTMLButtonElement;
/** The tab's removals, in the order made. */
let bassRemovals: BassRemoval[] = [];
let bassRemover = new BassRemover();

function showBassBack(): void {
  bassBackBtn.hidden = bassRemovals.length === 0;
  bassBackBtn.textContent = t("bass.back", { count: bassRemovals.length });
}

/** Play the score with `next` removed; how many notes the last of them
 * took (`null` without a loaded score). A chord pick on a beat whose notes
 * changed no longer fits it: it goes. */
function setBassRemovals(next: BassRemoval[]): number | null {
  bassRemovals = next;
  const score = api.score;
  let lastCount: number | null = null;
  if (score && scoreReady) {
    notesChanged(score, () => {
      chordRewriter.restoreAll();
      const touched = bassRemover.changedBeats;
      const shown = new Map(touched.map((beat) => [beat, [...beat.notes]]));
      bassRemover.restoreAll();
      bassRemover = new BassRemover();
      for (const removal of bassRemovals) lastCount = bassRemover.apply(score, removal);
      const changed = [...new Set([...touched, ...bassRemover.changedBeats])].filter((beat) => {
        const before = shown.get(beat) ?? bassRemover.original(beat) ?? beat.notes;
        return before.length !== beat.notes.length || before.some((note, index) => note !== beat.notes[index]);
      });
      chordPicks = withoutBeats(chordPicks, changed.map(beatAddress));
      putChordPicks(score);
    });
  }
  showChordsWritten();
  showBassBack();
  return lastCount;
}

function removeBass(mode: BassMode): void {
  const state = selectionState();
  if (removeBassBlock(state, mode) !== null || state.bars === null || state.track === null) return;
  if (refusedWhileEditing()) return;
  closeChordPopover();
  closePositionsDialog();
  const removal: BassRemoval = { track: state.track, firstBar: state.bars.firstBar, lastBar: state.bars.lastBar, mode };
  const kept = bassRemovals;
  const count = setBassRemovals([...kept, removal]);
  if (count === 0) {
    // Nothing went: not kept (the model is as it was).
    bassRemovals = kept;
    showBassBack();
    showToast("info", t("bass.none"));
  } else if (count !== null) {
    showToast("success", t("bass.removed", { count }));
  }
}

bassBackBtn.addEventListener("click", () => {
  closeChordPopover();
  closePositionsDialog();
  setBassRemovals([]);
});

chordsWrittenBtn.addEventListener("click", () => {
  closeChordPopover();
  setChordPicks([]);
});

/** Where a beat starts in the score (ticks, as written). */
function beatTick(beat: alphaTab.model.Beat): number {
  return beat.voice.bar.masterBar.start + beat.displayStart;
}

/** The tempo bar `index` is played at (its last tempo change on or
 * before it). */
function tempoAt(score: alphaTab.model.Score, index: number): number {
  for (let bar = Math.min(index, score.masterBars.length - 1); bar >= 0; bar--) {
    const changes = score.masterBars[bar].tempoAutomations;
    if (changes.length > 0) return changes[changes.length - 1].value;
  }
  return score.tempo;
}

/** The notes struck just before `tick` (`direction` −1) or just after it
 * (+1) on `staff`, as written, outside the chord's own beats; within two
 * bars. */
function neighbourOf(
  staff: alphaTab.model.Staff,
  tick: number,
  direction: -1 | 1,
  own: Set<alphaTab.model.Beat>,
  bar: number,
): Neighbour | null {
  let best: number | null = null;
  let notes: Neighbour["notes"] = [];
  for (let index = Math.max(0, bar - 2); index <= Math.min(staff.bars.length - 1, bar + 2); index++) {
    for (const voice of staff.bars[index].voices) {
      for (const beat of voice.beats) {
        if (own.has(beat) || beat.isRest || beat.graceType !== alphaTab.model.GraceType.None) continue;
        const at = beatTick(beat);
        if (direction < 0 ? at >= tick : at <= tick) continue;
        const written = chordRewriter.written(beat);
        if (written.length === 0) continue;
        const closer = best === null || (direction < 0 ? at > best : at < best);
        if (closer) {
          best = at;
          notes = [...written];
        } else if (at === best) {
          notes.push(...written);
        }
      }
    }
  }
  if (best === null) return null;
  const score = staff.track.score;
  return { notes, seconds: secondsBetween(Math.abs(tick - best), tempoAt(score, bar)) };
}

/** The beat whose chord named `text` is drawn near (`x`, `y`) of the
 * rendered score. alphaTab's bar bounds cover the staff lines only, not
 * the chord band above them. */
function chordBeatAt(x: number, y: number, text: string): alphaTab.model.Beat | null {
  return drawnBeatAt(x, y, (beat) => beat.chord?.name.trim() === text);
}

/** The beat with a scale label reading `text` drawn near (`x`, `y`). */
function scaleLabelBeatAt(x: number, y: number, text: string): alphaTab.model.Beat | null {
  return drawnBeatAt(x, y, (beat) => scalesView.isLabel(beat) && (beat.text ?? "").includes(text));
}

/** The beat `matches` accepts drawn nearest above or on (`x`, `y`). */
function drawnBeatAt(x: number, y: number, matches: (beat: alphaTab.model.Beat) => boolean): alphaTab.model.Beat | null {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const lookup = (api as any).renderer?.boundsLookup;
  if (!lookup) return null;
  const spots: ChordSpot<alphaTab.model.Beat>[] = [];
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  for (const system of (lookup.staffSystems ?? []) as any[]) {
    const bounds = system.realBounds;
    if (!bounds || y < bounds.y || y > bounds.y + bounds.h) continue;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    for (const masterBar of (system.bars ?? []) as any[]) {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      for (const bar of (masterBar.bars ?? []) as any[]) {
        const area = bar.realBounds;
        if (!area) continue;
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        for (const beatBounds of (bar.beats ?? []) as any[]) {
          const beat = beatBounds.beat as alphaTab.model.Beat;
          if (!matches(beat)) continue;
          spots.push({ item: beat, top: area.y, bottom: area.y + area.h, x: beatBounds.onNotesX ?? beatBounds.realBounds.x });
        }
      }
    }
  }
  return chordAtPoint(spots, x, y);
}

function closeChordPopover(): void {
  openChord = null;
  chordPopover.hidden = true;
  chordPopover.replaceChildren();
}

function rewritesOf(open: OpenChord, alternative: Alternative, kind: AlternativeKind): BeatRewrite[] {
  return rewrittenBeats(open.written, open.asked, alternative, kind).map((notes, index) => ({
    at: beatAddress(open.beats[index]),
    notes,
  }));
}

function pickWritten(open: OpenChord): void {
  setChordPicks(withoutBeats(chordPicks, open.beats.map(beatAddress)));
  drawChordPopover();
}

function drawChordPopover(): void {
  const open = openChord;
  if (!open) return;
  const addresses = open.beats.map(beatAddress);
  renderChordPopover(chordPopover, {
    name: open.name,
    bar: open.bar,
    stringCount: open.staff.tuning.length,
    state: open.state,
    changed: open.beats.some((beat) => chordRewriter.isChanged(beat)),
    isShown: (alternative, kind) =>
      alternative.written
        ? withoutBeats(chordPicks, addresses).length === chordPicks.length
        : isPicked(chordPicks, rewritesOf(open, alternative, kind)),
    onPick: (alternative, kind) => {
      if (alternative.written) {
        pickWritten(open);
        return;
      }
      setChordPicks(withPick(chordPicks, { beats: rewritesOf(open, alternative, kind) }));
      drawChordPopover();
    },
    onWritten: () => pickWritten(open),
    onClose: closeChordPopover,
  });
  chordPopover.hidden = false;
  const place = popoverPlace(open.x, open.y, chordPopover.offsetWidth, chordPopover.offsetHeight, window.innerWidth, window.innerHeight);
  chordPopover.style.left = `${place.left}px`;
  chordPopover.style.top = `${place.top}px`;
}

/** Open the popover for the chord on `beat`, clicked at (`x`, `y`). */
async function openChordAlternatives(beat: alphaTab.model.Beat, x: number, y: number): Promise<void> {
  const staff = beat.voice.bar.staff;
  const chordId = beat.chordId;
  const detected = chordId !== null ? detectedChordBeats.get(chordId) : undefined;
  const beats = (detected ?? [beat])
    .filter((other) => other.voice.bar.staff === staff)
    .sort((left, right) => beatTick(left) - beatTick(right) || left.voice.index - right.voice.index);
  const written = beats.map((other) => chordRewriter.written(other));
  // One group of notes per onset: two voices struck together are one chord.
  const groups = new Map<number, ChordBeats[number]>();
  beats.forEach((other, index) => groups.set(beatTick(other), [...(groups.get(beatTick(other)) ?? []), ...written[index]]));
  const tab = staff.showTablature && staff.tuning.length > 0 && !staff.isPercussion && written.some((notes) => notes.length > 0);
  const own = new Set(beats);
  const first = beats.length > 0 ? beatTick(beats[0]) : 0;
  const last = beats.length > 0 ? beatTick(beats[beats.length - 1]) : 0;
  const barIndex = beat.voice.bar.index;
  const request = alternativesRequest(
    staff.tuning,
    staff.capo,
    [...groups.values()],
    neighbourOf(staff, first, -1, own, barIndex),
    neighbourOf(staff, last, 1, own, barIndex),
  );
  // Other voicings put one set of notes on each beat: one voice only.
  request.chord.block = request.chord.block && groups.size === beats.length;
  const open: OpenChord = {
    name: beat.chord?.name ?? "",
    bar: barIndex + 1,
    staff,
    beats,
    written,
    asked: request.notes,
    block: request.chord.block,
    state: tab ? { kind: "loading" } : { kind: "no-tab" },
    x,
    y,
  };
  openChord = open;
  drawChordPopover();
  if (!tab) return;
  try {
    const res = await postJson("/api/chords/alternatives", request);
    if (openChord !== open) return;
    if (!res.ok) {
      const err = await parseApiError(res);
      open.state = { kind: "failed", detail: `${err.error}: ${err.detail}` };
    } else {
      open.state = { kind: "ready", alternatives: await res.json() as Alternatives, block: open.block };
    }
  } catch (e) {
    if (openChord !== open) return;
    open.state = { kind: "failed", detail: e instanceof Error ? e.message : String(e) };
  }
  drawChordPopover();
}

scoreContainer.addEventListener("click", (event) => {
  if (!api.score || !scoreReady || loopSelection.phase !== "idle") return;
  const target = event.target;
  if (!(target instanceof Element) || target.namespaceURI !== "http://www.w3.org/2000/svg" || target.localName !== "text") return;
  const text = target.textContent?.trim() ?? "";
  if (text === "") return;
  const box = atContainer.getBoundingClientRect();
  const beat = chordBeatAt(event.clientX - box.left, event.clientY - box.top, text);
  if (beat) {
    void openChordAlternatives(beat, event.clientX, event.clientY);
    return;
  }
  const labelled = scaleLabelBeatAt(event.clientX - box.left, event.clientY - box.top, text);
  if (labelled) scalesView.open(labelled, event.clientX, event.clientY);
});

// Escape or a click elsewhere closes it (before the page's own Escape).
document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || openChord === null) return;
  closeChordPopover();
  event.stopPropagation();
}, true);
document.addEventListener("mousedown", (event) => {
  if (openChord !== null && event.target instanceof Node && !chordPopover.contains(event.target)) closeChordPopover();
}, true);

// ── scoreLoaded ───────────────────────────────────────────────────────────────
api.scoreLoaded.on((score) => {
  placeholder.style.display = "none";

  const title = score.title || "Guitar Score Viewer";
  document.title = title;
  scoreTitle.textContent = title;

  // Open sidebar on first load so the user sees the track list.
  if (!sidebar.classList.contains("open")) {
    sidebar.classList.add("open");
    sidebarToggle.textContent = "‹ Tracks";
  }

  buildTrackList(score.tracks as Array<{ name: string }>);
  instrumentScoreLoaded(score);

  // Audio-sync diagnostics: which player mode alphaTab picked and whether the
  // GP file carried an embedded backing track + sync points.
  const flat = (score as unknown as { exportFlatSyncPoints?: () => unknown[] })
    .exportFlatSyncPoints?.() ?? [];
  const backing = (score as unknown as { backingTrack?: { rawAudioFile?: unknown } })
    .backingTrack?.rawAudioFile;
  const diag = {
    playerMode: (api as unknown as { playerMode?: unknown }).playerMode,
    backingTrack: backing ? (backing as Uint8Array).length : 0,
    syncPoints: flat.length,
  };
  console.info("[score]", diag);
  (window as unknown as Record<string, unknown>).__scoreDiag = diag;
  scoreReady = true;
  scoreHasBackingTrack = diag.backingTrack > 0;
  applyClickAvailability();
  updateTransportButtons();
  setTransportPosition(formatPosition({ bar: 1, beat: 1, beatsPerBar: 1 }));
  loopSetBtn.disabled = false;
  updateTempoBpm();
  // alphaTab creates the player right after this event; hook it next tick
  // (the worker boots asynchronously, so no SoundFont failure can be missed).
  setTimeout(hookSoundFontFailure, 0);

  if (currentScoreId) {
    void fetchRepeats(currentScoreId);
    void fetchForm(currentScoreId);
    void fetchFingering(currentScoreId);
    void fetchScoreInfo(currentScoreId);
  }
});

// ── postRenderFinished — redraw overlays after each render ───────────────────
api.postRenderFinished.on(() => {
  if (repeatsVisible) drawRepeatsOverlay();
  if (formVisible) drawFormOverlay();
  if (fingeringVisible && fingeringStyle === "beside") drawFingeringOverlay();
  saveasSvgBtn.disabled = false;
  saveasSvgBtn.title = "Download score as SVG";
});

// ── Track selector ────────────────────────────────────────────────────────────
let singleSelect = false;
/** The current score's track indicators from `/info` (10.1); empty until
 * they arrive. */
let trackInfos: TrackInfo[] = [];
/** The tracks' bar efforts by bar, from `trackInfos` (19.3). */
let barEffortCache = new Map<number, Map<number, BarEffort>>();

function barEffortsOf(track: number): Map<number, BarEffort> {
  let found = barEffortCache.get(track);
  if (!found) {
    found = barEffortIndex(infoForTrack(trackInfos, track)?.effort_bars);
    barEffortCache.set(track, found);
  }
  return found;
}
const PREF_HIDE_EMPTY_TRACKS = "hideEmptyTracks";

function buildTrackList(tracks: Array<{ name: string }>): void {
  trackList.innerHTML = "";
  trackInfos = [];
  barEffortCache = new Map();
  // A new score model: the previous one's projections are gone with it.
  lyricSources.clear();
  lyricOriginals.clear();
  refreshLyricsExports();
  tracks.forEach((track, i) => {
    const label = document.createElement("label");
    label.className = "track-item";
    label.dataset.index = String(i);

    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.checked = true;
    cb.dataset.index = String(i);
    cb.addEventListener("change", () => applyTrackSelection(cb));

    const body = document.createElement("div");
    body.className = "track-body";
    const head = document.createElement("div");
    head.className = "track-head";
    const name = document.createElement("span");
    name.className = "track-name";
    name.textContent = track.name;
    name.title = track.name;
    head.append(buildTrackStar(i, track.name), name);
    body.append(head);

    label.append(cb, body, trackMenu.button(i, track.name));
    trackList.appendChild(label);
  });
  orderTrackList();
}

// ── Track order (Part 13.2): view only, kept per file on the server ──────────
// The timeline's rows, the sidebar's tracks and the score's staves follow it.
/** `null`: the file's order. */
let trackOrder: TrackOrder = null;

/** The sidebar's tracks in the order (their elements moved, not rebuilt). */
function orderTrackList(): void {
  const items = [...trackList.querySelectorAll<HTMLLabelElement>(".track-item")];
  const byIndex = new Map(items.map((item) => [parseInt(item.dataset.index ?? "-1", 10), item]));
  for (const index of trackOrder ?? fileOrder(items.length)) {
    const item = byIndex.get(index);
    if (item) trackList.appendChild(item);
  }
}

/** Show `order` everywhere; `save`: keep it on the server for this file. */
function applyTrackOrder(order: TrackOrder, save: boolean): void {
  const score = api.score;
  trackOrder = order && !isFileOrder(order) ? order : null;
  orderTrackList();
  if (score) {
    const shown = api.tracks;
    const sorted = inOrder(shown, trackOrder);
    if (sorted.some((track, position) => track !== shown[position])) renderShownTracks(sorted);
  }
  refreshOrderWrite();
  timelineView.refresh();
  mixerView.refresh();
  if (save && currentScorePath && score) void saveTrackOrder(currentScorePath, score.tracks.map((track) => track.name));
}

async function saveTrackOrder(path: string, names: string[]): Promise<void> {
  try {
    const res = trackOrder
      ? await fetch("/api/track-order", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ path, tracks: savedOrder(trackOrder, names) }),
      })
      : await fetch("/api/track-order/reset", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ path }),
      });
    if (!res.ok && res.status !== 503) {
      const err = await parseApiError(res);
      showToast("error", t("timeline.orderSaveFailed"), err.detail || err.error);
    }
  } catch (e) {
    showToast("error", t("timeline.orderSaveFailed"), e instanceof Error ? e.message : String(e));
  }
}

/** The file's path is known: show it in the order kept for it. */
async function loadTrackOrder(): Promise<void> {
  const path = currentScorePath;
  if (!path) return;
  try {
    const res = await fetch(`/api/track-order?${new URLSearchParams({ path })}`);
    if (!res.ok || path !== currentScorePath) return;
    const { tracks } = await res.json() as { tracks: OrderedTrack[] | null };
    const score = api.score;
    if (!score) return;
    applyTrackOrder(resolveOrder(tracks, score.tracks.map((track) => track.name)), false);
  } catch {
    // The file's order stays.
  }
}

/** The playing-style threshold in percent (Settings), the default when
 * unset or unreadable. */
function styleThreshold(): number {
  try {
    return clampStyleThreshold(browserStorage()?.getItem(PREF_STYLE_THRESHOLD));
  } catch {
    return clampStyleThreshold(null);
  }
}

/** A row of track icons, each with its tooltip. */
function buildIconSpan(className: string, icons: TrackIcon[]): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = className;
  for (const icon of icons) {
    const glyph = document.createElement("span");
    glyph.className = `track-icon track-icon-${icon.kind}`;
    glyph.textContent = icon.glyph;
    glyph.title = icon.title;
    glyph.setAttribute("aria-label", icon.title);
    span.append(glyph);
  }
  return span;
}

/** Effort badges (19.3), each with its tooltip; `null` without one. */
function buildEffortBadges(className: string, badges: EffortBadge[]): HTMLSpanElement | null {
  if (badges.length === 0) return null;
  const span = document.createElement("span");
  span.className = className;
  for (const badge of badges) {
    const pill = document.createElement("span");
    pill.className = `effort-badge effort-${badge.level}`;
    pill.textContent = badge.text;
    pill.title = badge.title;
    span.append(pill);
  }
  return span;
}

/** Add the 10.1 indicators (icons, occupancy strip) to the track list once
 * the score's info is in. */
function decorateTrackList(): void {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const measureCount: number = ((api.score as any)?.masterBars ?? []).length;
  trackList.querySelectorAll<HTMLLabelElement>(".track-item").forEach((item) => {
    const info = infoForTrack(trackInfos, parseInt(item.dataset.index ?? "-1", 10));
    const head = item.querySelector<HTMLDivElement>(".track-head");
    const body = item.querySelector<HTMLDivElement>(".track-body");
    if (!info || !head || !body) return;
    item.querySelector(".track-icons")?.remove();
    item.querySelector(".track-efforts")?.remove();
    item.querySelector(".track-strip")?.remove();

    head.append(buildIconSpan("track-icons", trackIconsWithStyle(info, styleThreshold())));
    const badge = effortBadge(info.effort);
    const efforts = badge ? buildEffortBadges("track-efforts", [badge]) : null;
    if (efforts) head.append(efforts);

    const strip = document.createElement("div");
    strip.className = "track-strip";
    strip.title = stripTitle(info, measureCount);
    strip.setAttribute("role", "button");
    strip.setAttribute("aria-label", `${info.name}: ${strip.title}. Click to jump to a bar.`);
    for (const segment of occupancySegments(info.occupancy, measureCount)) {
      const fill = document.createElement("span");
      fill.className = "track-strip-fill";
      fill.style.left = `${segment.left}%`;
      fill.style.width = `${segment.width}%`;
      strip.append(fill);
    }
    strip.addEventListener("click", (event) => {
      // Inside the <label>: don't toggle the track's checkbox.
      event.preventDefault();
      event.stopPropagation();
      const bounds = strip.getBoundingClientRect();
      if (bounds.width <= 0) return;
      jumpToMeasure(measureAtFraction((event.clientX - bounds.left) / bounds.width, measureCount));
    });
    body.append(strip);

    item.querySelector(".track-lyrics")?.remove();
    if (showsLyricsControl(info, trackInfos)) body.append(buildLyricsControl(info));
  });
  applyHideEmptyTracks();
  restoreLyricChoices();
}

// ── Lyrics from another track (10.2) ──────────────────────────────────────────
/** The current score's file name (from `/info`): the key of its remembered
 * lyrics choices; `null` until it arrives. */
let currentFileName: string | null = null;
/** Target track index → the track whose lyrics it shows. */
const lyricSources = new Map<number, number>();
/** Target track index → its own lyrics, kept while another's are shown. */
const lyricOriginals = new Map<number, BarLyrics>();
const LYRICS_CONTROL_TITLE = "Show another track's lyrics on this one";

/** A track's lyric beats as drawn now: voice 1 of its first staff, bar by
 * bar (where Guitar Pro keeps lyrics). */
function lyricBars(trackIndex: number): LyricBar[] {
  const staff = api.score?.tracks[trackIndex]?.staves[0];
  return staff ? staff.bars.map((bar) => bar.voices[0]?.beats ?? []) : [];
}

/** A source track's own lyrics, even while it shows another track's. */
function sourceLyricBars(trackIndex: number): LyricBar[] {
  const bars = lyricBars(trackIndex);
  const own = lyricOriginals.get(trackIndex);
  return own ? withLyrics(bars, own) : bars;
}

/** Show `source`'s lyrics on `target`, or with `null` its own again (the
 * kept copy, exactly). Returns what was copied; doesn't render. */
function setLyricsSource(target: number, source: number | null): ProjectionStats | null {
  const bars = lyricBars(target);
  const own = lyricOriginals.get(target);
  if (source === null) {
    if (own) writeLyrics(bars, own);
    lyricOriginals.delete(target);
    lyricSources.delete(target);
    return null;
  }
  if (!own) lyricOriginals.set(target, snapshotLyrics(bars));
  const projection = projectLyrics(sourceLyricBars(source), bars);
  writeLyrics(bars, projection.lyrics);
  lyricSources.set(target, source);
  return projection.stats;
}

/** Apply a choice and reflect it on its select: the summary as tooltip, and
 * a notice when syllables were merged or dropped (or none found). */
function applyLyricsChoice(target: number, source: number | null, select: HTMLSelectElement): void {
  const stats = setLyricsSource(target, source);
  refreshLyricsExports();
  refreshLyricsSave();
  if (source === null || !stats) {
    select.title = LYRICS_CONTROL_TITLE;
    return;
  }
  const name = infoForTrack(trackInfos, source)?.name ?? `Track ${source + 1}`;
  const summary = projectionSummary(name, stats);
  select.title = summary;
  if (needsNotice(stats)) showToast("info", summary);
}

/** The "🎤 from [none ▾]" row under a track. */
function buildLyricsControl(info: TrackInfo): HTMLElement {
  const row = document.createElement("div");
  row.className = "track-lyrics";
  const caption = document.createElement("span");
  caption.className = "track-lyrics-caption";
  caption.textContent = "🎤 from";
  const select = document.createElement("select");
  select.className = "track-lyrics-select";
  select.dataset.index = String(info.index);
  select.setAttribute("aria-label", `${info.name}: show lyrics from another track`);
  select.append(new Option("none", ""));
  for (const source of lyricSourcesFor(trackInfos, info.index)) {
    select.append(new Option(source.name, String(source.index)));
  }
  select.value = String(lyricSources.get(info.index) ?? "");
  select.title = LYRICS_CONTROL_TITLE;
  select.addEventListener("change", () => {
    const source = select.value === "" ? null : parseInt(select.value, 10);
    applyLyricsChoice(info.index, source, select);
    if (currentFileName) saveLyricChoice(browserStorage(), currentFileName, info.index, source);
    api.render();
  });
  const save = document.createElement("button");
  save.type = "button";
  save.className = "track-lyrics-save";
  save.dataset.index = String(info.index);
  save.textContent = t("lyricsEdit.save");
  save.title = t("lyricsEdit.saveTitle");
  save.setAttribute("aria-label", save.title);
  save.hidden = !canSaveLyrics(info.index);
  save.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    saveShownLyrics(info.index);
  });
  // Inside the <label>: a click beside the select mustn't toggle the
  // track's checkbox (one on the select doesn't).
  row.addEventListener("click", (event) => {
    if (event.target !== select) event.preventDefault();
  });
  row.append(caption, select, save);
  return row;
}

/** Re-apply this file's remembered choices that still make sense. */
function restoreLyricChoices(): void {
  if (!currentFileName) return;
  let applied = false;
  for (const [target, source] of loadLyricChoices(browserStorage(), currentFileName)) {
    if (lyricSources.has(target)) continue;
    if (!lyricSourcesFor(trackInfos, target).some((info) => info.index === source)) continue;
    const select = trackList.querySelector<HTMLSelectElement>(
      `.track-lyrics-select[data-index="${target}"]`,
    );
    if (!select) continue;
    select.value = String(source);
    applyLyricsChoice(target, source, select);
    applied = true;
  }
  if (applied) api.render();
}

// ── Lyrics written into the file (22.5) ───────────────────────────────────────
// The lyrics a track shows from another saved as its own (💾 beside its
// select, or its menu), a track's own removed (its menu › "Remove
// lyrics…"); the file is written through the shared edit pipeline, then
// loaded again. Not for GP3 (no lyrics) nor MuseScore files (written
// without).

/** The open file may get lyrics written into it. */
function canEditLyrics(): boolean {
  return scoreReady && canEditScore() && canWriteLyrics(currentFileName);
}

/** `target` shows another track's lyrics that may be saved into the file. */
function canSaveLyrics(target: number): boolean {
  return canEditLyrics() && lyricSources.has(target);
}

/** Show each 💾 where its track's shown lyrics may be saved, and the
 * tracks' menus. */
function refreshLyricsSave(): void {
  trackList.querySelectorAll<HTMLButtonElement>(".track-lyrics-save").forEach((button) => {
    button.hidden = !canSaveLyrics(parseInt(button.dataset.index ?? "-1", 10));
  });
  trackMenu.refresh();
}

function saveShownLyrics(target: number): void {
  const source = lyricSources.get(target);
  if (source !== undefined && canSaveLyrics(target)) lyricsEditView.saveProjection(target, source);
}

/** A track's own lyric lines (not those shown from another). */
function ownLyricLines(index: number): ReturnType<typeof lyricLines> {
  return lyricLines(sourceLyricBars(index));
}

// The lyrics shown elsewhere in downloads, extracts and MIDI exports: a
// "🎤 Lyrics as shown" checkbox in each, shown while a choice is active
// and checked by default; the server says what its format couldn't keep.

/** The shown choices, for the server. */
function shownLyricsFrom(): LyricsFrom[] {
  return lyricsFromPairs(lyricSources);
}

/** Show the "as shown" checkboxes while a choice is active, and point the
 * download links at it. */
function refreshLyricsExports(): void {
  const active = lyricSources.size > 0;
  for (const id of ["saveas-lyrics-wrap", "extract-lyrics-wrap", "midi-lyrics-from-wrap"]) {
    const wrap = document.getElementById(id);
    if (wrap) wrap.hidden = !active;
  }
  updateSaveasLinks();
}

/** The choices an export takes: none unless one is active (its checkbox
 * shown) and its checkbox is checked. */
function exportLyricsFrom(checkboxId: string): LyricsFrom[] {
  const box = document.getElementById(checkboxId) as HTMLInputElement | null;
  return box?.checked ? shownLyricsFrom() : [];
}

/** Tell what the server's format couldn't keep of the shown lyrics. */
function showLyricsNotice(res: Response): void {
  const notice = parseLyricsNotice(res.headers.get(LYRICS_NOTICE_HEADER));
  if (!notice) return;
  const lines = lyricsNoticeKinds(notice).map((kind) => {
    switch (kind) {
      case "moved": return t("lyrics.notice.moved", { count: notice.moved });
      case "keptSource": return t("lyrics.notice.keptSource");
      case "unsupported": return t("lyrics.notice.unsupported");
    }
  });
  if (lines.length > 0) showToast("info", lines.join(" · "));
}

/** "Hide empty tracks": list only the tracks that play something. */
function applyHideEmptyTracks(): void {
  trackList.querySelectorAll<HTMLLabelElement>(".track-item").forEach((item) => {
    const info = infoForTrack(trackInfos, parseInt(item.dataset.index ?? "-1", 10));
    item.hidden = hideEmptyTracks.checked && info !== undefined && isEmptyTrack(info);
  });
}

hideEmptyTracks.checked = loadFlag(browserStorage(), PREF_HIDE_EMPTY_TRACKS, false);
hideEmptyTracks.addEventListener("change", () => {
  saveFlag(browserStorage(), PREF_HIDE_EMPTY_TRACKS, hideEmptyTracks.checked);
  applyHideEmptyTracks();
});

function applyTrackSelection(changed: HTMLInputElement): void {
  const score = api.score;
  if (!score) return;

  if ((singleSelect || editor.editing()) && changed.checked) {
    // Behave like a radio: uncheck siblings.
    trackList
      .querySelectorAll<HTMLInputElement>("input[type=checkbox]")
      .forEach((cb) => { if (cb !== changed) cb.checked = false; });
  }

  const selected = Array.from(
    trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]:checked")
  ).map((cb) => parseInt(cb.dataset.index ?? "0"));

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  renderShownTracks(inOrder((score as any).tracks.filter((_: unknown, i: number) => selected.includes(i)), trackOrder));
}

// Track-mode radio: "all" | "current"
document.querySelectorAll<HTMLInputElement>('input[name="track-mode"]').forEach((radio) => {
  radio.addEventListener("change", () => {
    singleSelect = radio.value === "current";
    if (radio.value === "all") {
      const score = api.score;
      trackList
        .querySelectorAll<HTMLInputElement>("input[type=checkbox]")
        .forEach((cb) => { cb.checked = true; });
      if (score) renderShownTracks(inOrder(score.tracks, trackOrder));
    }
  });
});

// ── Sidebar toggle ────────────────────────────────────────────────────────────
sidebarToggle.addEventListener("click", () => {
  sidebar.classList.toggle("open");
  sidebarToggle.textContent = sidebar.classList.contains("open") ? "‹ Tracks" : "Tracks ›";
});

// ── File input ────────────────────────────────────────────────────────────────
fileInput.addEventListener("change", () => {
  const file = fileInput.files?.[0];
  if (file) void uploadFile(file);
  fileInput.value = ""; // allow re-selecting the same file
});

// ── Drag and drop: a file dropped on any page opens in a new tab ─────────────
const dropZone = document.getElementById("pages")!;
dropZone.addEventListener("dragover", (e) => {
  e.preventDefault();
  dropZone.classList.add("drag-over");
});
dropZone.addEventListener("dragleave", (e) => {
  // Leaving for a child isn't leaving the zone.
  if (!dropZone.contains(e.relatedTarget as Node | null)) dropZone.classList.remove("drag-over");
});
dropZone.addEventListener("drop", (e) => {
  e.preventDefault();
  dropZone.classList.remove("drag-over");
  const file = e.dataTransfer?.files[0];
  if (file) void uploadFile(file);
});

// ── Rendering mode buttons ────────────────────────────────────────────────────
document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const mode = btn.dataset.mode ?? "notation-tab";
    localStorage.setItem(PREF_MODE, mode);
    document.querySelectorAll(".mode-btn").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    api.settings.display.staveProfile = profileFor(mode);
    api.updateSettings();
    api.render();
  });
});

// ── Layout buttons ────────────────────────────────────────────────────────────
document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const layout = btn.dataset.layout ?? "page";
    localStorage.setItem(PREF_LAYOUT, layout);
    document.querySelectorAll(".layout-btn").forEach((b) => b.classList.remove("active"));
    btn.classList.add("active");
    api.settings.display.layoutMode =
      layoutModeMap[layout] ?? alphaTab.LayoutMode.Page;
    api.updateSettings();
    api.render();
  });
});

// ── Zoom ──────────────────────────────────────────────────────────────────────
const ZOOM_MIN = 50;
const ZOOM_MAX = 200;
const ZOOM_STEP = 10;

function setZoomPct(pct: number): void {
  const clamped = Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, Math.round(pct)));
  const scale = clamped / 100;
  zoomSlider.value = String(clamped);
  zoomValue.textContent = `${clamped}%`;
  localStorage.setItem(PREF_SCALE, String(scale));
  api.settings.display.scale = scale;
  api.updateSettings();
  api.render();
}

function currentZoomPct(): number {
  return parseInt(zoomSlider.value, 10) || 100;
}

zoomSlider.addEventListener("input", () => setZoomPct(parseInt(zoomSlider.value, 10)));

// ── Print ─────────────────────────────────────────────────────────────────────
// alphaTab's print: a popup renders the shown tracks again at A4 width
// (portrait for the page layout, landscape for horizontal), every system
// (no lazy loading), at 80 %, black on white whatever the score's theme,
// then opens the print dialog. The page itself only shows what fits the
// window, laid out at its width (Ctrl+P still prints it, see print.css).
document.getElementById("print-btn")!.addEventListener("click", () => {
  if (!api.score) return;
  // alphaTab opens its print window and puts its page in synchronously:
  // catch the window to put the track setups' presets above the score
  // (Overlays › Setups on).
  const nativeOpen = window.open;
  let preview: Window | null = null;
  window.open = (...args: Parameters<typeof window.open>) => {
    preview = nativeOpen.apply(window, args);
    return preview;
  };
  try {
    api.print(undefined, { display: { resources: { ...SCORE_THEMES.white.colors } } });
    const doc = (preview as Window | null)?.document;
    const page = doc?.body.firstElementChild as HTMLElement | null | undefined;
    const block = doc ? setupsView.printBlock(doc) : null;
    if (doc && page && block) {
      block.style.width = page.style.width;
      doc.body.insertBefore(block, page);
    }
  } catch (e) {
    // `window.open` refused (a popup blocker): alphaTab can't fill it.
    showToast("error", "Printing failed", e instanceof Error && /null/.test(e.message)
      ? "The browser blocked the print window: allow popups for this page"
      : e instanceof Error ? e.message : String(e));
  } finally {
    window.open = nativeOpen;
  }
});

// ── Measure cursor (status bar) ───────────────────────────────────────────────
let currentMeasure = 1;

api.beatMouseDown.on((beat) => {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const bar = (beat as any)?.voice?.bar;
  if (bar !== undefined) {
    currentMeasure = (bar.index as number) + 1;
    statusBar.textContent = `Measure ${currentMeasure}`;
    updateSectionNav();
  }
  // Clicking a beat also moves the playback cursor there.
  if (beat) showBeatPosition(beat);
});

// ── Repeats toggle ────────────────────────────────────────────────────────────
repeatsBtn.addEventListener("click", () => {
  repeatsVisible = !repeatsVisible;
  repeatsBtn.classList.toggle("active", repeatsVisible);
  if (repeatsVisible) {
    drawRepeatsOverlay();
  } else {
    removeRepeatsOverlay();
  }
});

// ── Form toggle ───────────────────────────────────────────────────────────────
formBtn.addEventListener("click", () => {
  formVisible = !formVisible;
  formBtn.classList.toggle("active", formVisible);
  if (formVisible) {
    renderFormLegend();
    drawFormOverlay();
  } else {
    formLegend.style.display = "none";
    removeFormOverlay();
  }
});

// ── Form track selector ───────────────────────────────────────────────────────
formTrackSelect.addEventListener("change", () => {
  activeFormTrackIdx = parseInt(formTrackSelect.value);
  renderFormInfo();
  updateSectionNav();
  if (formVisible) {
    renderFormLegend();
    drawFormOverlay();
  }
});

// ── Expand sequence ───────────────────────────────────────────────────────────
expandSeqBtn.addEventListener("click", () => {
  sequenceExpanded = !sequenceExpanded;
  if (sequenceExpanded) {
    renderSequence();
    sequenceList.style.display = "";
    expandSeqBtn.textContent = "Hide sequence";
  } else {
    sequenceList.style.display = "none";
    expandSeqBtn.textContent = "Show sequence";
  }
});

// ── Fingering toggle ──────────────────────────────────────────────────────────
fingeringButtons.forEach((button) => {
  button.addEventListener("click", () => {
    const choice = button.dataset.fingering;
    setFingering(choice === "beside" || choice === "colored" ? choice : "off");
  });
});
reflectFingeringButtons();

// ── Marker search ─────────────────────────────────────────────────────────────

interface MarkerInfo {
  measure: number;
  title: string;
}

let markersData: MarkerInfo[] = [];
/** The open score's moodbar; empty until its info came. */
let scoreMood: PlayedMoodSlice[] = [];

/** Score info: the markers (6.3) and the tracks' content indicators (10.1). */
async function fetchScoreInfo(id: string): Promise<void> {
  try {
    const res = await fetch(`/api/score/${id}/info`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Score info failed: ${err.error}`, err.detail);
      return;
    }
    const info = await res.json() as {
      file_name?: string;
      path?: string | null;
      favorite?: boolean;
      favorite_tracks?: FavoriteTrack[];
      markers?: MarkerInfo[];
      tracks?: TrackInfo[];
      mood?: PlayedMoodSlice[];
    };
    // A score loaded meanwhile has its own info coming.
    if (id !== currentScoreId) return;
    currentFavoriteTracks = info.favorite_tracks ?? [];
    markersData = info.markers ?? [];
    renderMarkersList("");
    currentFileName = info.file_name ?? null;
    currentScorePath = info.path ?? null;
    if (currentScorePath) favoritePaths = withFavorite(favoritePaths, currentScorePath, info.favorite === true);
    if (currentScorePath) onScorePathKnown(id, currentScorePath);
    void audioSource.scoreKnown();
    refreshEditAffordance();
    void setupsView.load();
    void playersView.load();
    void loadTrackOrder();
    updateScoreStar();
    trackInfos = info.tracks ?? [];
    barEffortCache = new Map();
    scoreMood = info.mood ?? [];
    decorateTrackList();
    // The effort shading reads the tracks' bar efforts.
    timelineView.refresh();
    refreshTrackStars();
    showFavoriteTrackOnce();
  } catch (e) {
    showToast("error", "Score info failed", e instanceof Error ? e.message : String(e));
  }
}

function renderMarkersList(filter: string): void {
  markersList.innerHTML = "";

  if (!markersData.length) {
    markersDivider.style.display = "none";
    markersLabel.style.display = "none";
    markersSearchWrap.style.display = "none";
    return;
  }

  markersDivider.style.display = "";
  markersLabel.style.display = "";
  markersSearchWrap.style.display = "";

  const lf = filter.toLowerCase();
  const visible = lf
    ? markersData.filter(
        (m) => m.title.toLowerCase().includes(lf) || String(m.measure).includes(lf),
      )
    : markersData;

  if (!visible.length) {
    const p = document.createElement("p");
    p.style.cssText = "padding:4px 10px;font-size:0.74rem;color:var(--text-faint);";
    p.textContent = "No match";
    markersList.appendChild(p);
    return;
  }

  for (const marker of visible) {
    const item = document.createElement("button");
    item.className = "marker-item";

    const bar = document.createElement("span");
    bar.className = "marker-bar";
    bar.textContent = String(marker.measure);

    const title = document.createElement("span");
    title.className = "marker-title";
    title.textContent = marker.title;
    title.title = marker.title;

    item.append(bar, title);
    item.addEventListener("click", () => jumpToMeasure(marker.measure));
    markersList.appendChild(item);
  }
}

markersSearch.addEventListener("input", () => renderMarkersList(markersSearch.value));

// ── Section navigation ────────────────────────────────────────────────────────
const sectionNav       = document.getElementById("section-nav")!;
const prevSectionBtn   = document.getElementById("prev-section-btn") as HTMLButtonElement;
const sectionIndicator = document.getElementById("section-indicator")!;
const nextSectionBtn   = document.getElementById("next-section-btn") as HTMLButtonElement;

function updateSectionNav(): void {
  const sections = activeFormTrack()?.sections ?? [];
  if (!sections.length) {
    sectionNav.classList.remove("visible");
    return;
  }
  sectionNav.classList.add("visible");

  const { current, previous, next } = sectionsAround(sections, currentMeasure);
  const section = current === null ? null : sections[current];
  sectionIndicator.textContent = section?.label ?? "–";
  sectionIndicator.title = section ? `${section.label}: bars ${section.bar_start}–${section.bar_end}` : "";

  prevSectionBtn.disabled = previous === null;
  nextSectionBtn.disabled = next === null;
}

function jumpToSection(direction: "previous" | "next"): void {
  const sections = activeFormTrack()?.sections ?? [];
  const index = sectionsAround(sections, currentMeasure)[direction];
  if (index !== null) jumpToMeasure(sections[index].bar_start);
}

function prevSection(): void {
  jumpToSection("previous");
}

function nextSection(): void {
  jumpToSection("next");
}

prevSectionBtn.addEventListener("click", prevSection);
nextSectionBtn.addEventListener("click", nextSection);

// ── Jump-to-measure ───────────────────────────────────────────────────────────
const jumpDialog = document.getElementById("jump-dialog")!;
const jumpInput  = document.getElementById("jump-input") as HTMLInputElement;
const jumpHint   = document.getElementById("jump-hint")!;

function openJumpDialog(): void {
  const score = api.score as unknown as { masterBars?: unknown[] } | null;
  if (!score) return;
  const total = (score.masterBars ?? []).length;
  jumpInput.max   = String(total);
  jumpInput.value = "";
  jumpHint.textContent = `1–${total}  ·  Enter · Esc`;
  jumpDialog.classList.add("visible");
  jumpInput.focus();
}

function closeJumpDialog(): void {
  jumpDialog.classList.remove("visible");
}

/** Go to bar `n` (1-based): at playback tick `tick` when given (a later pass
 * of the bar, from the timeline's played order), else where it first plays. */
function jumpToMeasure(n: number, tick?: number): void {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const score = api.score as any;
  if (!score) return;
  const masterBars: unknown[] = score.masterBars ?? [];
  if (n < 1 || n > masterBars.length) return;

  // Set tick position (scrolls cursor when player is active; no-op when disabled).
  // Playback ticks count the repeats: a bar after one isn't at its written
  // tick (`start`), the tick cache knows where it first plays.
  const masterBar = score.masterBars[n - 1] as alphaTab.model.MasterBar | undefined;
  const barTick = tick ?? (masterBar ? (api.tickCache?.getMasterBarStart(masterBar) ?? masterBar.start) : undefined);
  if (barTick !== undefined) {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    (api as any).tickPosition = barTick;
  }

  // Scroll the score container to the bar using rendered bounds
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const boundsLookup = (api as any).renderer?.boundsLookup;
  if (boundsLookup) {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const allBars: any[] = (boundsLookup.staffSystems ?? []).flatMap((ss: any) => ss.bars ?? []);
    const target = allBars.find((mb) => (mb.index ?? -1) === n - 1);
    if (target?.realBounds) {
      scoreContainer.scrollTo({ top: Math.max(0, target.realBounds.y - 32), behavior: "smooth" });
    }
  }
}

jumpInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    const n = parseInt(jumpInput.value, 10);
    if (!isNaN(n)) jumpToMeasure(n);
    closeJumpDialog();
    e.preventDefault();
  } else if (e.key === "Escape") {
    closeJumpDialog();
    e.preventDefault();
  }
});

// Close when clicking outside the dialog
jumpDialog.addEventListener("mousedown", (e) => e.stopPropagation());
document.addEventListener("mousedown", () => {
  if (jumpDialog.classList.contains("visible")) closeJumpDialog();
});

// ── Global keyboard shortcuts (Part 9.3) ─────────────────────────────────────

const MODE_CYCLE = ["notation-tab", "notation", "tab"] as const;

/** Cycle through rendering modes: N+T → Notation → Tab → N+T. */
function cycleRenderingMode(): void {
  const current = localStorage.getItem(PREF_MODE) ?? "notation-tab";
  const idx = MODE_CYCLE.indexOf(current as typeof MODE_CYCLE[number]);
  const next = MODE_CYCLE[(idx + 1) % MODE_CYCLE.length];
  const btn = document.querySelector<HTMLButtonElement>(`.mode-btn[data-mode="${next}"]`);
  btn?.click();
}

/** Fire a click on the button that owns a given overlay toggle. */
function toggleRepeatsOverlay(): void { repeatsBtn.click(); }
/** `f`: fingering off, or back on in the last style. */
function toggleFingeringOverlay(): void { setFingering(fingeringVisible ? "off" : fingeringStyle); }

/** Space / Escape and the toolbar buttons. alphaTab ignores these until the
 * player is ready for playback; the guard covers a missing player. */
function tryPlayPause(): void {
  // Just edited: the new MIDI first, then play.
  if (editMidiTimer !== null && !playerPlaying) {
    playAfterEdit = true;
    rebuildEditedMidi();
    return;
  }
  try { api.playPause(); }
  catch (err) { console.warn("[transport] playPause failed", err); }
}
function tryStop(): void {
  try { api.stop(); }
  catch (err) { console.warn("[transport] stop failed", err); }
}

// ── Transport controls (Part 4.2) ────────────────────────────────────────────
playBtn.addEventListener("click", tryPlayPause);
stopBtn.addEventListener("click", tryStop);

// Player state shared with the SoundFont section below. Declared before any
// alphaTab subscription: its emitters fire handlers synchronously on `.on()`.
let scoreReady = false;
let scoreHasBackingTrack = false;
let soundFontReady = false;
let currentSoundFont: SoundFontChoice | null = null;
let playerPlaying = false;

function updateTransportButtons(): void {
  const view = transportView({
    scoreReady,
    hasBackingTrack: scoreHasBackingTrack || audioSource.recording(),
    soundFontReady,
    soundFontLabel: currentSoundFont?.label ?? null,
    playing: playerPlaying,
    playKey: keymap.keys.playPause[0] ? strokeLabel(keymap.keys.playPause[0], keyNames()) : null,
  });
  playBtn.disabled = view.playDisabled;
  stopBtn.disabled = view.stopDisabled;
  playBtn.textContent = view.playLabel;
  playBtn.title = view.playTitle;
}

/** Only touch the DOM when the text actually changes: position events fire
 * many times per second during playback. */
function setTransportPosition(text: string): void {
  if (transportPos.textContent !== text) transportPos.textContent = text;
}
function setTransportTime(text: string): void {
  if (transportTime.textContent !== text) transportTime.textContent = text;
}

function showBeatPosition(beat: BeatLike): void {
  const position = positionOfBeat(beat);
  setTransportPosition(formatPosition(position));
  setupsView.showBar(position.bar);
  scalesView.showBar(position.bar);
  // While playing, the timeline follows the playback tick (the right pass of
  // a repeated bar); the beat names only the written bar.
  if (!playerPlaying) timelineView.showPosition(position.bar, (position.beat - 1) / position.beatsPerBar);
  if (playerPlaying && position.bar !== currentMeasure) {
    // Keep the section navigator in step with playback.
    currentMeasure = position.bar;
    updateSectionNav();
  }
}

/** Beat under a playback tick — for updates while not playing (stop, seek),
 * when alphaTab does not fire `playedBeatChanged`. */
function beatAtTick(tick: number): BeatLike | null {
  const cache = api.tickCache;
  const tracks = api.tracks;
  if (!cache || tracks.length === 0) return null;
  const trackLookup = new Set(tracks.map((track) => track.index));
  return cache.findBeat(trackLookup, tick)?.beat ?? null;
}

api.playerStateChanged.on((e) => {
  playerPlaying = e.state === alphaTab.synth.PlayerState.Playing;
  updateTransportButtons();
});

// Fires only while playing; bar = written bar (repeats replay bar numbers).
api.playedBeatChanged.on((beat) => showBeatPosition(beat));

api.playerPositionChanged.on((e) => {
  if (!scoreReady) return;
  setTransportTime(formatElapsed(e.currentTime, e.endTime));
  if (!playerPlaying) {
    const beat = beatAtTick(e.currentTick);
    if (beat) showBeatPosition(beat);
  }
  if (!tickCacheStale) timelineView.showTick(e.currentTick);
  updateInstrumentNotes(e.currentTick);
  syncGameClock(e.currentTick);
});

// ── Instrument view: strings / piano at the bottom ───────────────────────────
// The notes sounding at the playback position, on a fretboard or a keyboard.
// Driven by the playback tick (not `activeBeatsChanged`, which fires only
// while playing and only for rendered tracks), so it also follows stop, seek
// and clicks, and shows a track that isn't rendered.

const instrumentPanel       = document.getElementById("instrument-panel")!;
const instrumentKind        = document.getElementById("instrument-kind")!;
const instrumentTrackSelect = document.getElementById("instrument-track") as HTMLSelectElement;
const instrumentNotesText   = document.getElementById("instrument-notes")!;
const instrumentBody        = document.getElementById("instrument-body")!;
const instrumentNotice      = document.getElementById("instrument-notice")!;
const instrumentSvg         = document.getElementById("instrument-svg")!;
const instrumentBase        = document.getElementById("instrument-base")!;
const instrumentScale       = document.getElementById("instrument-scale")!;
const instrumentOverlay     = document.getElementById("instrument-overlay")!;
const instrumentPrefButtons  = document.querySelectorAll<HTMLButtonElement>(".instrument-btn");
const instrumentRangeButtons = document.querySelectorAll<HTMLButtonElement>(".instrument-range-btn");

const INSTRUMENT_CYCLE: InstrumentPref[] = ["off", "auto", "strings", "piano"];

function readPref(key: string): string | null {
  try { return browserStorage()?.getItem(key) ?? null; } catch { return null; }
}
function writePref(key: string, value: string): void {
  try { browserStorage()?.setItem(key, value); } catch { /* storage unavailable */ }
}

let instrumentPref: InstrumentPref = parseInstrumentPref(readPref(PREF_INSTRUMENT));
let instrumentRange: InstrumentRange = parseInstrumentRange(readPref(PREF_INSTRUMENT_RANGE));
/** The current score's tracks; empty until a score loads. */
let instrumentTracks: InstrumentTrack[] = [];
let instrumentTrackIndex: number | null = null;
/** The user chose the track: keep it when the view changes. */
let instrumentTrackChosen = false;
let instrumentResolved: ResolvedView = { view: "off", notice: null };
let instrumentFretboard: ReturnType<typeof fretboardLayout> | null = null;
let instrumentPiano: ReturnType<typeof pianoLayout> | null = null;
/** Last playback tick seen, to redraw after a change of view or size. */
let instrumentTick = 0;
/** Identity of the notes drawn; `null` forces the next redraw. */
let instrumentDrawnKey: string | null = null;
/** Identity of the scale marks drawn on the neck. */
let instrumentScaleKey: string | null = null;
/** The bar the instrument last showed (0-based): its scale stays over rests. */
let instrumentBar = 0;
/** From `scoreLoaded` until `midiLoaded`, `api.tickCache` is the previous
 * score's: don't read it. */
let tickCacheStale = false;

// ── Bottom panel: Instrument | Timeline | Mixer (Part 13.1) ──────────────────
// One panel: with more than one on, its tabs pick which shows (the others
// keep their state); it closes when all are off. Game mode needs the
// instrument.
const timelinePanel = document.getElementById("timeline-panel")!;
const timelineBtn = document.getElementById("timeline-btn") as HTMLButtonElement;
const mixerPanel = document.getElementById("mixer-panel")!;
const mixerBtn = document.getElementById("mixer-btn") as HTMLButtonElement;
const bottomTabs = document.getElementById("bottom-tabs")!;
const bottomTabButtons = bottomTabs.querySelectorAll<HTMLButtonElement>("[data-bottom]");
let timelineOpen = false;
let mixerOpen = false;
/** The tap editor: asked for from the sync panel, shown over a recording. */
let tapOpen = false;
const tapPanel = document.getElementById("tap-panel")!;
let bottomTab: BottomTab = "instrument";

/** The bottom panel's tabs that are on, in the tab strip's order. */
function openBottomTabs(): BottomTab[] {
  const open: BottomTab[] = [];
  if (effectiveInstrumentPref() !== "off" && instrumentTracks.length > 0) open.push("instrument");
  if (timelineOpen && api.score !== null) open.push("timeline");
  if (mixerOpen && api.score !== null) open.push("mixer");
  if (tapOpen && audioSource.recording()) open.push("sync");
  return open;
}

/** The bottom panel's tab to show, or `null` when it's closed. */
function activeBottomTab(): BottomTab | null {
  const open = openBottomTabs();
  if (gameMode && open.includes("instrument")) return "instrument";
  return open.includes(bottomTab) ? bottomTab : open[0] ?? null;
}

/** Show the tabs (more than one on), the timeline or the mixer (its tab
 * active). */
function layoutBottomPanel(active: BottomTab | null): void {
  const open = openBottomTabs();
  bottomTabs.hidden = open.length < 2 || gameMode;
  bottomTabButtons.forEach((button) => {
    button.hidden = !open.includes(button.dataset.bottom as BottomTab);
    const selected = button.dataset.bottom === active;
    button.setAttribute("aria-selected", String(selected));
    button.classList.toggle("active", selected);
  });
  const wasHidden = timelinePanel.hidden;
  timelinePanel.hidden = active !== "timeline";
  if (wasHidden && !timelinePanel.hidden) timelineView.shown();
  mixerPanel.hidden = active !== "mixer";
  tapPanel.hidden = active !== "sync";
  audioSource.editor.refresh();
}

function setTapOpen(open: boolean): void {
  tapOpen = open;
  if (open) bottomTab = "sync";
  refreshInstrument();
}

function setTimelineOpen(open: boolean): void {
  timelineOpen = open;
  if (open) bottomTab = "timeline";
  reflectToggle(timelineBtn, open);
  refreshInstrument();
}

function setMixerOpen(open: boolean): void {
  mixerOpen = open;
  if (open) bottomTab = "mixer";
  reflectToggle(mixerBtn, open);
  refreshInstrument();
}

timelineBtn.addEventListener("click", () => setTimelineOpen(!timelineOpen));
mixerBtn.addEventListener("click", () => setMixerOpen(!mixerOpen));
bottomTabButtons.forEach((button) =>
  button.addEventListener("click", () => {
    const picked = button.dataset.bottom;
    bottomTab = picked === "timeline" || picked === "mixer" || picked === "sync" ? picked : "instrument";
    refreshInstrument();
  })
);

function currentInstrumentTrack(): InstrumentTrack | null {
  return instrumentTracks.find((track) => track.index === instrumentTrackIndex) ?? null;
}

/** The view asked for; in game mode "Off" counts as "Auto". */
function effectiveInstrumentPref(): InstrumentPref {
  return gameMode && instrumentPref === "off" ? "auto" : instrumentPref;
}

function reflectInstrumentButtons(): void {
  instrumentPrefButtons.forEach((button) => reflectToggle(button, button.dataset.instrument === instrumentPref));
  instrumentRangeButtons.forEach((button) => reflectToggle(button, button.dataset.range === instrumentRange));
}

function pickDefaultInstrumentTrack(): void {
  instrumentTrackIndex = defaultTrack(instrumentTracks, effectiveInstrumentPref(), api.tracks.map((track) => track.index));
}

/** The tracks shown changed (a lick, a restored tab, the sidebar's
 * checkboxes): the instrument follows them, unless a track was picked in its
 * header. Picked at load time only, it stayed on the first track shown. */
function followShownTracks(): void {
  if (instrumentTrackChosen || instrumentTracks.length === 0) return;
  const previous = instrumentTrackIndex;
  pickDefaultInstrumentTrack();
  if (instrumentTrackIndex !== previous) refreshInstrument();
}

api.postRenderFinished.on(followShownTracks);

function setInstrumentPref(pref: InstrumentPref): void {
  instrumentPref = pref;
  // Asked for the instrument view: show it (the timeline keeps its tab).
  if (pref !== "off") bottomTab = "instrument";
  writePref(PREF_INSTRUMENT, pref);
  if (!instrumentTrackChosen) pickDefaultInstrumentTrack();
  reflectInstrumentButtons();
  refreshInstrument();
}

function cycleInstrumentPref(): void {
  const next = (INSTRUMENT_CYCLE.indexOf(instrumentPref) + 1) % INSTRUMENT_CYCLE.length;
  setInstrumentPref(INSTRUMENT_CYCLE[next]);
}

function setInstrumentRange(range: InstrumentRange): void {
  instrumentRange = range;
  writePref(PREF_INSTRUMENT_RANGE, range);
  reflectInstrumentButtons();
  refreshInstrument();
}

function fillInstrumentTrackSelect(): void {
  instrumentTrackSelect.replaceChildren(
    ...instrumentTracks.map((track) => {
      const option = document.createElement("option");
      option.value = String(track.index);
      option.textContent = track.isPercussion ? `${track.name} (drums)` : track.name;
      return option;
    }),
  );
}

/** A new score: summarise its tracks and start on the best one. */
function instrumentScoreLoaded(score: alphaTab.model.Score): void {
  instrumentTracks = score.tracks.map((track) => instrumentTrack(track as TrackLike));
  instrumentTrackChosen = false;
  instrumentTick = 0;
  tickCacheStale = true;
  gameHighway = EMPTY_HIGHWAY;
  gameHighwayCache = null;
  gameBtn.disabled = false;
  pickDefaultInstrumentTrack();
  fillInstrumentTrackSelect();
  refreshInstrument();
}

/** The loaded model's pitches changed (a transposition): read its tracks
 * again, keeping the instrument track chosen. */
function instrumentScoreChanged(score: alphaTab.model.Score): void {
  instrumentTracks = score.tracks.map((track) => instrumentTrack(track as TrackLike));
  instrumentDrawnKey = null;
  gameHighway = EMPTY_HIGHWAY;
  gameHighwayCache = null;
  fillInstrumentTrackSelect();
  refreshInstrument();
}

/** Show or hide the panel and redraw the instrument for the current choices. */
function refreshInstrument(): void {
  const track = currentInstrumentTrack();
  const pref = effectiveInstrumentPref();
  const active = activeBottomTab();
  instrumentPanel.hidden = active !== "instrument";
  layoutBottomPanel(active);
  instrumentResolved = instrumentPanel.hidden ? { view: "off", notice: null } : resolveView(pref, track);
  refreshGame();
  if (instrumentPanel.hidden) return;

  const { view, notice } = instrumentResolved;
  const viewName = view === "strings" ? "Strings" : view === "piano" ? "Piano" : "";
  instrumentKind.textContent = pref === "auto" ? `Auto${viewName ? ` · ${viewName}` : ""}` : viewName || "Instrument";
  if (instrumentTrackIndex !== null) instrumentTrackSelect.value = String(instrumentTrackIndex);
  instrumentNotice.textContent = notice ?? "";
  instrumentNotice.hidden = notice === null;
  instrumentSvg.toggleAttribute("hidden", view === "off");
  instrumentNotesText.textContent = "";
  // In game mode the panel shows its header only: nothing to draw below.
  if (gameMode) {
    instrumentFretboard = null;
    instrumentPiano = null;
  } else {
    drawInstrumentBase(track);
  }
  instrumentDrawnKey = null;
  updateInstrumentNotes(instrumentTick);
}

function sizeInstrumentSvg(width: number, height: number): void {
  instrumentSvg.setAttribute("width", String(width));
  instrumentSvg.setAttribute("height", String(height));
  instrumentSvg.setAttribute("viewBox", `0 0 ${width} ${height}`);
}

/** The instrument without notes (strings); the piano is drawn whole with its
 * notes in `updateInstrumentNotes`. */
function drawInstrumentBase(track: InstrumentTrack | null): void {
  instrumentFretboard = null;
  instrumentPiano = null;
  instrumentBase.innerHTML = "";
  instrumentOverlay.innerHTML = "";
  instrumentScale.innerHTML = "";
  instrumentScaleKey = null;
  if (!track) return;
  const width = instrumentBody.clientWidth;
  if (instrumentResolved.view === "strings") {
    instrumentFretboard = fretboardLayout(width, track.tuning.length, fretCount(instrumentRange, track));
    sizeInstrumentSvg(instrumentFretboard.width, instrumentFretboard.height);
    instrumentBase.innerHTML = fretboardSvg(instrumentFretboard, track);
  } else if (instrumentResolved.view === "piano") {
    const [low, high] = pianoRange(instrumentRange, track);
    instrumentPiano = pianoLayout(width, low, high);
    sizeInstrumentSvg(instrumentPiano.width, instrumentPiano.height);
  }
}

/** Light the notes of the chosen track sounding at `tick`. */
function updateInstrumentNotes(tick: number): void {
  instrumentTick = tick;
  // A row of Other positions hovered: it stays until the pointer leaves.
  if (positionsPreviewing) return;
  if (instrumentPanel.hidden || instrumentTrackIndex === null || instrumentResolved.view === "off") return;
  const cache = tickCacheStale ? null : api.tickCache as TickCacheLike | null;
  const beats = beatsAtTick(cache, instrumentTrackIndex, tick);
  const notes: SoundingNote[] = soundingNotes(beats, instrumentTrackIndex);
  // Overlays › Scales: the scale of the bar played, behind its notes.
  const beatBar = (beats[0] as unknown as alphaTab.model.Beat | undefined)?.voice.bar.index;
  if (beatBar !== undefined) instrumentBar = beatBar;
  const scale = scalesView.marksAt(instrumentTrackIndex, instrumentBar);
  const scaleKey = scaleMarksKey(scale);
  const key = `${notesKey(notes)}|${scaleKey}`;
  if (key === instrumentDrawnKey) return;
  instrumentDrawnKey = key;
  const track = currentInstrumentTrack();
  if (instrumentFretboard && track && scaleKey !== instrumentScaleKey) {
    instrumentScale.innerHTML = fretboardScaleSvg(instrumentFretboard, track, scale);
    instrumentScaleKey = scaleKey;
  }
  instrumentOverlay.innerHTML = instrumentFretboard
    ? fretboardNotesSvg(instrumentFretboard, notes)
    : instrumentPiano ? pianoSvg(instrumentPiano, notes, scale) : "";
  const scaleName = scalesView.nameAt(instrumentTrackIndex, instrumentBar);
  instrumentNotesText.textContent = [notesSummary(notes), scaleName ?? ""].filter((part) => part !== "").join("  ·  ");
}

instrumentPrefButtons.forEach((button) =>
  button.addEventListener("click", () => setInstrumentPref(parseInstrumentPref(button.dataset.instrument)))
);
instrumentRangeButtons.forEach((button) =>
  button.addEventListener("click", () => setInstrumentRange(parseInstrumentRange(button.dataset.range)))
);
instrumentTrackSelect.addEventListener("change", () => {
  instrumentTrackIndex = parseInt(instrumentTrackSelect.value, 10);
  instrumentTrackChosen = true;
  refreshInstrument();
  instrumentTrackSelect.blur(); // give keyboard shortcuts back
});
// The tick cache arrives with the MIDI, after `scoreLoaded`.
api.midiLoaded.on(() => {
  tickCacheStale = false;
  instrumentDrawnKey = null;
  updateInstrumentNotes(instrumentTick);
  refreshGame();
  // Played order and bar durations come from the tick cache.
  timelineView.ticksReady();
});

// Refit the instrument when the window (or the panel) changes width.
let instrumentWidth = 0;
let instrumentResizeFrame = 0;
new ResizeObserver(() => {
  const width = instrumentBody.clientWidth;
  if (width === instrumentWidth || instrumentPanel.hidden) return;
  instrumentWidth = width;
  cancelAnimationFrame(instrumentResizeFrame);
  instrumentResizeFrame = requestAnimationFrame(refreshInstrument);
}).observe(instrumentPanel);

reflectInstrumentButtons();

// ── Game mode: notes slide onto the fretboard / keyboard ─────────────────────
// Replaces the score (kept rendered, hidden, so leaving is instant) with a
// canvas highway for the instrument panel's track and view. The player's
// position reports drive a clock that runs on between them, so notes move
// smoothly at the frame rate.

const gameBtn             = document.getElementById("game-btn") as HTMLButtonElement;
const gameView            = document.getElementById("game-view")!;
const gameCanvas          = document.getElementById("game-canvas") as HTMLCanvasElement;
const gameLookaheadWrap   = document.getElementById("game-lookahead-wrap")!;
const gameLookaheadInput  = document.getElementById("game-lookahead") as HTMLInputElement;
const gameLookaheadOutput = document.getElementById("game-lookahead-value")!;

let gameMode = false;
let gameColoring: NoteColoring = parseNoteColoring(readPref(PREF_GAME_COLORS));
let gameLookahead = parseLookahead(readPref(PREF_GAME_LOOKAHEAD));
let gameHighway: Highway = EMPTY_HIGHWAY;
/** The tick cache and track `gameHighway` was built from. */
let gameHighwayCache: unknown = null;
let gameHighwayTrack: number | null = null;
const gameClock: PlaybackClock = { ms: 0, at: 0, playing: false, rate: 1 };
let gameFrame = 0;
/** A position report this close behind the running clock is jitter, not a seek. */
const CLOCK_JITTER_MS = 80;

function setGameMode(enabled: boolean): void {
  if (enabled && !api.score) return;
  if (enabled) editor.leave();
  gameMode = enabled;
  document.body.classList.toggle("game-mode", enabled);
  gameView.hidden = !enabled;
  gameLookaheadWrap.hidden = !enabled;
  reflectToggle(gameBtn, enabled);
  if (!instrumentTrackChosen) pickDefaultInstrumentTrack();
  refreshInstrument();
  if (enabled) {
    // Position reports aren't followed outside game mode: catch up.
    gameClock.ms = tickToMs(gameHighway.tempo, instrumentTick);
    gameClock.at = performance.now();
    requestGameFrame();
  } else {
    cancelAnimationFrame(gameFrame);
    gameFrame = 0;
  }
}

/** (Re)build the highway when the track or the tick cache changed, and redraw. */
function refreshGame(): void {
  if (!gameMode) return;
  const cache = tickCacheStale ? null : api.tickCache;
  if (cache !== gameHighwayCache || instrumentTrackIndex !== gameHighwayTrack) {
    gameHighwayCache = cache;
    gameHighwayTrack = instrumentTrackIndex;
    gameHighway = cache && instrumentTrackIndex !== null
      ? buildHighway(cache as HighwayCacheLike, instrumentTrackIndex)
      : EMPTY_HIGHWAY;
    gameClock.ms = tickToMs(gameHighway.tempo, instrumentTick);
    gameClock.at = performance.now();
  }
  requestGameFrame();
}

function requestGameFrame(): void {
  if (!gameMode || gameFrame) return;
  gameFrame = requestAnimationFrame(() => {
    gameFrame = 0;
    drawGameFrame();
    if (gameClock.playing) requestGameFrame();
  });
}

function fingerColorOf(note: HighwayNote): string | undefined {
  if (instrumentTrackIndex === null) return undefined;
  const picked = pickedFingers.get(pickedFingerKey(instrumentTrackIndex, note.bar, note.onset, note.string, note.tabFret));
  if (picked !== undefined) return picked > 0 ? fingerColor(picked) || undefined : undefined;
  const assignment = findAssignment(
    fingeringLookup,
    instrumentTrackIndex,
    note.bar,
    note.onset,
    note.string,
    note.tabFret,
  );
  return assignment ? fingerColor(assignment.finger) || undefined : undefined;
}

function drawGameFrame(): void {
  const width = gameView.clientWidth;
  const height = gameView.clientHeight;
  if (width <= 0 || height <= 0) return;
  const ratio = window.devicePixelRatio || 1;
  const pixelWidth = Math.round(width * ratio);
  const pixelHeight = Math.round(height * ratio);
  if (gameCanvas.width !== pixelWidth || gameCanvas.height !== pixelHeight) {
    gameCanvas.width = pixelWidth;
    gameCanvas.height = pixelHeight;
  }
  const ctx = gameCanvas.getContext("2d");
  if (!ctx) return;
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);

  const track = currentInstrumentTrack();
  const { view, notice } = instrumentResolved;
  if (!track || view === "off") {
    ctx.fillStyle = "#141414";
    ctx.fillRect(0, 0, width, height);
    drawCentredText(ctx, { width, height }, notice ?? "Pick a track to play.");
    return;
  }
  drawGame(ctx, {
    width,
    height,
    view,
    track,
    range: instrumentRange,
    highway: gameHighway,
    nowMs: clockTime(gameClock, performance.now()),
    lookaheadMs: gameLookahead * 1000,
    coloring: gameColoring,
    fingerColorOf,
  });
}

/** A position report from the player. */
function syncGameClock(tick: number): void {
  if (!gameMode) return;
  const now = performance.now();
  const reported = tickToMs(gameHighway.tempo, tick);
  const shown = clockTime(gameClock, now);
  // Small steps back are report jitter: ease toward them instead of jumping.
  const jitter = gameClock.playing && reported < shown && shown - reported < CLOCK_JITTER_MS;
  gameClock.ms = jitter ? reported + (shown - reported) / 2 : reported;
  gameClock.at = now;
  gameClock.rate = api.playbackSpeed;
  requestGameFrame();
}

function setGameClockPlaying(playing: boolean): void {
  const now = performance.now();
  gameClock.ms = clockTime(gameClock, now);
  gameClock.at = now;
  gameClock.playing = playing;
  requestGameFrame();
}

// Registered here, after the game state above: alphaTab may call a
// `playerStateChanged` handler as soon as it's registered, and one
// registered earlier reached `gameClock` before it existed, which stopped
// the whole page at startup.
api.playerStateChanged.on((e) => setGameClockPlaying(e.state === alphaTab.synth.PlayerState.Playing));

function setGameLookahead(seconds: number): void {
  gameLookahead = parseLookahead(String(seconds));
  writePref(PREF_GAME_LOOKAHEAD, String(gameLookahead));
  gameLookaheadInput.value = String(gameLookahead);
  gameLookaheadOutput.textContent = formatLookahead(gameLookahead);
  requestGameFrame();
}

/** From the Settings dialog. */
function setGameColoring(coloring: NoteColoring): void {
  gameColoring = coloring;
  writePref(PREF_GAME_COLORS, coloring);
  requestGameFrame();
}

gameBtn.addEventListener("click", () => setGameMode(!gameMode));
gameLookaheadInput.addEventListener("input", () => setGameLookahead(Number(gameLookaheadInput.value)));
gameLookaheadInput.addEventListener("change", () => gameLookaheadInput.blur()); // give shortcuts back
new ResizeObserver(() => requestGameFrame()).observe(gameView);
gameLookaheadInput.value = String(gameLookahead);
gameLookaheadOutput.textContent = formatLookahead(gameLookahead);

// ── Tempo, loop, count-in (Part 4.3) ─────────────────────────────────────────
// alphaTab's player wrapper stores speed / looping / count-in / metronome and
// re-applies them to every synth it creates, so these can be set before a
// score loads.

const PREF_COUNT_IN  = "countIn";
const PREF_METRONOME = "metronome";

let speedPct = DEFAULT_SPEED_PCT;

function setSpeedPct(pct: number): void {
  speedPct = clampSpeedPct(pct);
  api.playbackSpeed = speedFactor(speedPct);
  tempoSlider.value = String(speedPct);
  tempoValue.textContent = formatSpeed(speedPct);
  updateTempoBpm();
}

/** Effective tempo next to the slider — the score's initial tempo scaled. */
function updateTempoBpm(): void {
  tempoBpm.textContent = formatBpm(effectiveBpm(api.score?.tempo ?? 0, speedPct));
}

// ── Practice this (Part 20.6) ────────────────────────────────────────────────
// The loop played from a slower speed, raised every few passes up to a
// target, then kept there (src/practiceRamp.ts). A pass is one loop played
// through: alphaTab fires `playerFinished` at each loop's end. Stop, pause,
// the loop off or changed, the speed moved by hand or another score end the
// run; all but the hand put the speed back. The dialog is with the
// selection menu's items below.

interface PracticeRun {
  settings: RampSettings;
  passesDone: number;
  /** The speed before the run, put back when it ends. */
  speedBefore: number;
  /** The loop range practised: another one ends the run. */
  startTick: number;
  endTick: number;
}

let practiceRun: PracticeRun | null = null;

function showPracticeStatus(): void {
  const run = practiceRun;
  practiceStatusBtn.hidden = run === null;
  if (!run) return;
  const point = rampPoint(run.settings, run.passesDone);
  const speed = formatSpeed(point.speed);
  practiceStatusBtn.textContent = t(point.reached ? "practice.reached" : "practice.status", { speed, pass: point.pass });
  practiceStatusBtn.classList.toggle("reached", point.reached);
  practiceStatusBtn.title = t("practice.status.title", {
    start: formatSpeed(run.settings.start),
    target: formatSpeed(run.settings.target),
    step: `${run.settings.step}%`,
    every: run.settings.every,
    passesWord: t("practice.passes", { count: run.settings.every }),
    before: formatSpeed(run.speedBefore),
  });
}

/** End the run; `restore` puts the speed from before it back, `announce`
 * says so in a toast. */
function endPractice(restore: boolean, announce = false): void {
  const run = practiceRun;
  if (!run) return;
  practiceRun = null;
  showPracticeStatus();
  if (!restore) return;
  setSpeedPct(run.speedBefore);
  if (announce) showToast("info", t("practice.ended", { count: run.passesDone, speed: formatSpeed(run.speedBefore) }));
}

/** Loop the current loop range with `settings`, from its start. Started
 * while stopped, playback starts (with the count-in when it's on); while
 * playing, it jumps to the range's start without one. */
function startPractice(settings: RampSettings): void {
  const range = api.playbackRange;
  if (!range) return;
  // A run replacing another keeps the speed from before the first.
  const speedBefore = practiceRun?.speedBefore ?? speedPct;
  practiceRun = null;
  setLooping(true);
  setSpeedPct(rampPoint(settings, 0).speed);
  practiceRun = { settings, passesDone: 0, speedBefore, startTick: range.startTick, endTick: range.endTick };
  showPracticeStatus();
  try {
    api.tickPosition = range.startTick;
    if (!playerPlaying) api.play();
  } catch (err) {
    console.warn("[practice] play failed", err);
  }
}

api.playerFinished.on(() => {
  const run = practiceRun;
  if (!run || !api.isLooping) return;
  run.passesDone += 1;
  const point = rampPoint(run.settings, run.passesDone);
  if (point.speed !== speedPct) setSpeedPct(point.speed);
  showPracticeStatus();
});

// Stop and pause end it (alphaTab's state is "paused" for both).
api.playerStateChanged.on((e) => {
  if (e.state !== alphaTab.synth.PlayerState.Playing) endPractice(true, true);
});

api.playbackRangeChanged.on((e) => {
  const run = practiceRun;
  const range = e.playbackRange;
  if (run && (!range || range.startTick !== run.startTick || range.endTick !== run.endTick)) endPractice(true);
});

api.scoreLoaded.on(() => endPractice(true));

practiceStatusBtn.addEventListener("click", () => endPractice(true));

/** A speed set from the slider or the keys: it ends a run, kept as set. */
function setSpeedByHand(pct: number): void {
  endPractice(false);
  setSpeedPct(pct);
}

tempoSlider.addEventListener("input", () => setSpeedByHand(parseInt(tempoSlider.value, 10)));
tempoSlider.addEventListener("dblclick", () => setSpeedByHand(DEFAULT_SPEED_PCT));

/** `window.localStorage`, or `null` where even accessing it throws. */
function browserStorage(): Storage | null {
  try { return window.localStorage; } catch { return null; }
}

/** Reflect an on/off toolbar toggle (visual + accessibility state). */
function reflectToggle(button: HTMLButtonElement, enabled: boolean): void {
  button.classList.toggle("active", enabled);
  button.setAttribute("aria-pressed", String(enabled));
}

function isToggleOn(button: HTMLButtonElement): boolean {
  return button.getAttribute("aria-pressed") === "true";
}

function setLooping(enabled: boolean): void {
  if (!enabled) endPractice(true);
  api.isLooping = enabled;
  reflectToggle(loopBtn, enabled);
}

loopBtn.addEventListener("click", () => setLooping(!api.isLooping));

// Two-click bar selection. Handled on `beatMouseUp`, which alphaTab fires
// *after* its own click handling — a plain click clears the playback range
// there, so the range has to be applied afterwards to stick.
let loopSelection: LoopSelection = IDLE_SELECTION;

function setLoopSelection(selection: LoopSelection): void {
  loopSelection = selection;
  const prompt = loopSelectionPrompt(selection);
  const selecting = prompt !== null;
  loopSetBtn.classList.toggle("active", selecting);
  loopSetBtn.setAttribute("aria-pressed", String(selecting));
  scoreContainer.classList.toggle("selecting-loop", selecting);
  statusBar.textContent = prompt ?? `Measure ${currentMeasure}`;
}

/** Leave loop-selection mode. Returns whether it was active (for Escape). */
function cancelLoopSelection(): boolean {
  if (loopSelection.phase === "idle") return false;
  setLoopSelection(IDLE_SELECTION);
  return true;
}

function toggleLoopSelection(): void {
  if (cancelLoopSelection() || !api.score) return;
  setLoopSelection(beginLoopSelection());
}

loopSetBtn.addEventListener("click", toggleLoopSelection);

/** Turn a bar range into a whole-bar MIDI tick range and loop it. Setting
 * `api.playbackRange` also makes alphaTab highlight the selection. */
function applyLoopBars(range: BarRange): void {
  const score = api.score;
  const cache = api.tickCache;
  if (!score || !cache) return;
  const firstBar = score.masterBars[range.firstBar];
  const lastBar = score.masterBars[range.lastBar];
  if (!firstBar || !lastBar) return;
  const ticks = loopTickRange(
    cache.getMasterBarStart(firstBar),
    cache.getMasterBarStart(lastBar),
    lastBar.calculateDuration(),
  );
  if (!ticks) {
    showToast("error", "Cannot loop these bars",
      `${formatBarRange(range)} do not form a forward range in playback order`);
    return;
  }
  api.playbackRange = ticks;
  setLooping(true);
}

/** Loop a stretch of the timeline's played order (13.3): from the start of
 * one pass of a bar to the end of a later pass of another. */
function applyLoopSteps(first: TimelineStep, last: TimelineStep): void {
  const ticks = loopTickRange(first.start, last.start, last.end - last.start);
  if (!ticks) return;
  api.playbackRange = ticks;
  setLooping(true);
}

api.beatMouseUp.on((beat) => {
  if (loopSelection.phase === "idle" || !beat) return;
  const step = selectLoopBar(loopSelection, beat.voice.bar.masterBar.index);
  setLoopSelection(step.selection);
  if (step.range) applyLoopBars(step.range);
});

/** The bars of the loop range (`null` without one, or when they can't be
 * told), and the track the selection was made on (the last beat pressed
 * outside the second click of "Set loop") — what "★ Save…" saves. */
let loopBars: BarRange | null = null;
let rangeTrack: number | null = null;

api.beatMouseDown.on((beat) => {
  if (!beat || loopSelection.phase === "awaitingEnd") return;
  rangeTrack = beat.voice.bar.staff.track.index;
});

function showLoopRange(range: { startTick: number; endTick: number } | null): void {
  loopRange.hidden = range === null;
  loopBars = null;
  if (range) {
    // Every written bar the range plays: a loop across a repeat (from the
    // timeline's played order) covers the bars of each pass.
    const covered = !tickCacheStale && api.tickCache
      ? coveredBarRange(api.tickCache.masterBars, range.startTick, range.endTick)
      : null;
    const startBeat = covered ? null : beatAtTick(range.startTick);
    const endBeat = covered ? null : beatAtTick(range.endTick);
    loopBars = covered ?? (startBeat && endBeat
      ? orderedBarRange(startBeat.voice.bar.masterBar.index, endBeat.voice.bar.masterBar.index)
      : null);
    // A drag selection from alphaTab itself lands here too.
    loopRangeLabel.textContent = loopBars ? formatBarRange(loopBars) : "Selection";
  }
  updateLickSave();
}

api.playbackRangeChanged.on((e) => {
  showLoopRange(e.playbackRange);
  timelineView.refresh();
});

loopClearBtn.addEventListener("click", () => {
  endPractice(true);
  cancelLoopSelection();
  api.playbackRange = null;
  showLoopRange(null);
});

/** Over a recording (ours or the file's) alphaTab's metronome is silent and
 * its count-in freezes the page: both are off. Ours has its own clicks
 * (audioSourceView.ts); the file's has none. */
function playingRecording(): boolean {
  return scoreHasBackingTrack || audioSource.recording();
}

function applyClickAvailability(): void {
  const off = playingRecording();
  api.countInVolume = off ? 0 : clickVolume(isToggleOn(countInBtn));
  api.metronomeVolume = off ? 0 : clickVolume(isToggleOn(metronomeBtn));
  for (const [button, title] of [[countInBtn, "transport.countIn.title"], [metronomeBtn, "transport.metronome.title"]] as const) {
    button.disabled = scoreHasBackingTrack;
    button.title = t(scoreHasBackingTrack ? "audio.noClick" : title);
  }
}

function setCountIn(enabled: boolean): void {
  api.countInVolume = playingRecording() ? 0 : clickVolume(enabled);
  reflectToggle(countInBtn, enabled);
  saveFlag(browserStorage(), PREF_COUNT_IN, enabled);
}

countInBtn.addEventListener("click", () => setCountIn(!isToggleOn(countInBtn)));

// ── Metronome (Part 4.4) ─────────────────────────────────────────────────────
// Clicks on every beat during playback (synthesizer and backing-track modes).

function setMetronome(enabled: boolean): void {
  api.metronomeVolume = playingRecording() ? 0 : clickVolume(enabled);
  reflectToggle(metronomeBtn, enabled);
  saveFlag(browserStorage(), PREF_METRONOME, enabled);
}

function toggleMetronome(): void {
  if (scoreHasBackingTrack) return;
  setMetronome(!isToggleOn(metronomeBtn));
}

metronomeBtn.addEventListener("click", toggleMetronome);

setSpeedPct(DEFAULT_SPEED_PCT);
setLooping(false);
setCountIn(loadFlag(browserStorage(), PREF_COUNT_IN, false));
setMetronome(loadFlag(browserStorage(), PREF_METRONOME, false));

// ── SoundFont loading (Part 4.1) ─────────────────────────────────────────────
// Priority: user override (Settings) > server SoundFont (`--soundfont`,
// config, or ~/.local/share/guitar-io/soundfonts/) > alphaTab's bundled one.

interface SoundFontInfo {
  available: boolean;
  name: string | null;
  size_bytes: number | null;
  url: string | null;
}

interface SoundFontChoice {
  url: string;
  label: string;
  /** Where the choice came from — a failed non-bundled font falls back. */
  source: "override" | "server" | "bundled";
}

const BUNDLED_CHOICE: SoundFontChoice = {
  url: BUNDLED_SOUNDFONT,
  label: BUNDLED_SOUNDFONT_LABEL,
  source: "bundled",
};

const soundFontStatus   = document.getElementById("soundfont-status")!;
const soundFontProgress = document.getElementById("soundfont-progress") as HTMLProgressElement;
const soundFontLabel    = document.getElementById("soundfont-label")!;


type SoundFontState = "loading" | "ready" | "error";

function setSoundFontStatus(state: SoundFontState, label: string, tooltip: string): void {
  soundFontStatus.hidden = false;
  soundFontStatus.className = state;
  soundFontLabel.textContent = label;
  soundFontStatus.title = tooltip;
}

function formatMegabytes(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/** Last path segment of a URL, for a readable label of a custom override. */
function labelFromUrl(url: string): string {
  const segment = url.split(/[?#]/)[0].split("/").filter(Boolean).pop() ?? url;
  try { return decodeURIComponent(segment); } catch { return segment; }
}

async function resolveSoundFont(): Promise<SoundFontChoice> {
  const override = localStorage.getItem(PREF_SOUNDFONT)?.trim();
  if (override) return { url: override, label: labelFromUrl(override), source: "override" };
  try {
    const res = await fetch("/api/soundfont/info");
    if (res.ok) {
      const info = await res.json() as SoundFontInfo;
      if (info.available && info.url) {
        return { url: info.url, label: info.name ?? "Server SoundFont", source: "server" };
      }
    }
  } catch { /* server unreachable — fall through to the bundled font */ }
  return BUNDLED_CHOICE;
}

/** Point alphaTab at `choice`. The URL is always stored in settings because
 * alphaTab reloads `settings.player.soundFont` whenever it (re)creates a
 * synthesizer worker — at startup, and when switching back from a
 * backing-track score. If a worker is already up, load it right away. */
function applySoundFont(choice: SoundFontChoice): void {
  currentSoundFont = choice;
  soundFontReady = false;
  updateTransportButtons();
  soundFontProgress.removeAttribute("value"); // indeterminate until first progress event

  api.settings.player.soundFont = choice.url;
  // In automatic mode the synthesizer only exists once a score is loaded, so
  // the (possibly large) download is deferred until then; the status pill
  // appears with the first progress event.
  if (api.player?.isReady) {
    setSoundFontStatus("loading", "SoundFont…", `Loading ${choice.label}`);
    api.loadSoundFont(choice.url, false);
  }
}

api.soundFontLoad.on((e) => {
  if (!currentSoundFont) return;
  if (e.total > 0) {
    const pct = Math.min(100, Math.round((e.loaded / e.total) * 100));
    soundFontProgress.max = 100;
    soundFontProgress.value = pct;
    setSoundFontStatus("loading", `SoundFont ${pct}%`,
      `Loading ${currentSoundFont.label}: ${formatMegabytes(e.loaded)} / ${formatMegabytes(e.total)}`);
  } else {
    setSoundFontStatus("loading", `SoundFont ${formatMegabytes(e.loaded)}`,
      `Loading ${currentSoundFont.label}`);
  }
});

api.soundFontLoaded.on(() => {
  soundFontReady = true;
  updateTransportButtons();
  const label = currentSoundFont?.label ?? "SoundFont";
  setSoundFontStatus("ready", `♪ ${label}`, `SoundFont loaded: ${label}`);
});

// A bad override URL or a corrupt file surfaces here (a 404 body also lands
// here, as the synthesizer fails to parse it). Fall back to the bundled font
// once so playback still works.
function onSoundFontLoadFailed(err: unknown): void {
  const failed = currentSoundFont;
  console.warn("[soundfont] load failed", failed, err);
  if (failed && failed.source !== "bundled") {
    showToast("error", "SoundFont failed to load",
      `${failed.label} — falling back to ${BUNDLED_SOUNDFONT_LABEL}`);
    applySoundFont(BUNDLED_CHOICE);
    return;
  }
  soundFontReady = false;
  updateTransportButtons();
  setSoundFontStatus("error", "SoundFont failed", "No SoundFont could be loaded — playback unavailable");
}

/** `api.player` stays null until alphaTab creates a player for the first
 * score (just after `scoreLoaded` fires). It returns a long-lived wrapper
 * that re-emits events from whichever synth instance is active, so
 * subscribing once is enough. */
let soundFontFailureHooked = false;
function hookSoundFontFailure(): void {
  const player = api.player;
  if (soundFontFailureHooked || !player) return;
  soundFontFailureHooked = true;
  player.soundFontLoadFailed.on(onSoundFontLoadFailed);
}

void resolveSoundFont().then(applySoundFont);

/** Truthy iff any dismissable overlay is currently visible. `Escape` should
 * dismiss the topmost overlay before falling through to `api.stop()`. */
function dismissTopOverlay(): boolean {
  if (closePopover()) return true;
  if (audioSource.closeSync()) return true;
  if (cancelLoopSelection()) return true;
  if (jumpDialog.classList.contains("visible")) { closeJumpDialog(); return true; }
  if (lickDialog.classList.contains("visible")) { closeLickDialog(); return true; }
  if (extractDialog.classList.contains("visible")) { closeExtractDialog(); return true; }
  if (midiDialog.classList.contains("visible")) { closeMidiDialog(); return true; }
  if (tabDialog.classList.contains("visible")) { closeTabDialog(); return true; }
  if (abcDialog.classList.contains("visible")) { closeAbcDialog(); return true; }
  if (pasteDialog.classList.contains("visible")) { closePasteDialog(); return true; }
  if (imageDialog.classList.contains("visible")) { closeImageDialog(); return true; }
  if (practiceDialog.classList.contains("visible")) { closePracticeDialog(); return true; }
  if (mbPicker.classList.contains("visible")) { closePicker(); return true; }
  if (settingsModal.classList.contains("visible")) { closeSettings(); return true; }
  if (closeMenus()) return true;
  return false;
}

document.addEventListener("keydown", (e) => {
  const tag = (document.activeElement as HTMLElement)?.tagName?.toLowerCase();
  if (tag === "input" || tag === "select" || tag === "textarea") return;
  // The Edit info dialog has its own keys (Esc closes it).
  if (isMetadataEditorOpen() || isOrganizerOpen() || isFileEditDialogOpen() || removeTracksView.isOpen() || lyricsEditView.isOpen() || chordEditView.isOpen()) return;

  // Escape (fixed) first dismisses any open overlay, then leaves game mode,
  // and only then stops playback.
  if (e.key === "Escape") {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (dismissTopOverlay()) { e.preventDefault(); return; }
    if (gameMode) { e.preventDefault(); setGameMode(false); return; }
    if (editor.editing() && activeScoreTab(tabs)) { e.preventDefault(); void requestLeaveEditing(); return; }
    tryStop();
    return;
  }
  // Settings open: its fields and buttons get the keys (Space clicks).
  if (settingsModal.classList.contains("visible")) return;

  const pressed: KeyEventLike = {
    key: e.key,
    code: e.code,
    ctrlKey: e.ctrlKey,
    altKey: e.altKey,
    shiftKey: e.shiftKey,
    metaKey: e.metaKey,
    altGraph: e.getModifierState("AltGraph"),
  };
  const editingHere = editor.editing() && activeScoreTab(tabs) !== null;
  // Edit mode's digits, by their place on the keyboard (AZERTY's digit row
  // needs no Shift): frets, and durations with Alt.
  const digit = /^(?:Digit|Numpad)([0-9])$/.exec(e.code);
  // On a standard staff, a key the editor has an action on is that action,
  // not a digit (AZERTY's `-` and `'` are on the digit row).
  const own = editingHere ? actionFor(keymap, pressed, true) : null;
  const taken = editor.row() === "score" && !e.altKey && !!e.code.startsWith("Digit") && own !== null && isEditorAction(own);
  // A repeat sign's keys (AZERTY types `|` with AltGr), and the digit after
  // one, before anything else a digit does.
  const modified = e.metaKey || (!pressed.altGraph && (e.ctrlKey || e.altKey));
  if (editingHere && isSignKey(e.key) && !modified && !(own !== null && isEditorAction(own))) {
    e.preventDefault();
    editor.sign(e.key);
    return;
  }
  if (editingHere && digit && !modified && !pressed.altGraph && editor.signDigit(Number(digit[1]))) {
    e.preventDefault();
    return;
  }
  // Voices, by the digits' places too.
  if (editingHere && digit && e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && !pressed.altGraph && own === null) {
    const voice = Number(digit[1]);
    if (voice >= 1 && voice <= 4) {
      e.preventDefault();
      editor.voice(voice);
      return;
    }
  }
  if (
    editingHere && digit && !taken && !e.ctrlKey && !e.metaKey && !e.getModifierState("AltGraph") &&
    // Shift only where it is what types the digit.
    (!e.shiftKey || /^[0-9]$/.test(e.key)) &&
    // The numpad without NumLock is arrows and Delete.
    (e.code.startsWith("Digit") || e.key.length === 1)
  ) {
    e.preventDefault();
    editor.digit(Number(digit[1]), e.altKey);
    return;
  }
  // Space ends a fret waiting for its second digit, rather than playing.
  // (A sign waiting for more, too.)
  if (editingHere && e.key === " " && editor.commit()) {
    e.preventDefault();
    return;
  }

  // The mixer, while shown: its rows of keys solo / mute the nth track.
  const mixerKey = rowFor(keymap, pressed);
  if (mixerKey && mixerView.shortcut(mixerKey.action === "mixerSolo" ? "solo" : "mute", mixerKey.position)) {
    e.preventDefault();
    return;
  }

  // The keys are the user's (Settings › Keyboard, keymap.ts). The editor's
  // only count on the score being edited.
  const action = actionFor(keymap, pressed, editingHere);
  // Note letters come after the editor's own keys and before the viewer's
  // (Shift+E is an E while editing).
  if (
    editingHere && /^[a-g]$/i.test(e.key) && !e.ctrlKey && !e.altKey && !e.metaKey &&
    !(action !== null && isEditorAction(action))
  ) {
    e.preventDefault();
    editor.letter(e.key.toLowerCase() as Letter, e.shiftKey);
    return;
  }
  switch (action) {
    case "editRest":
    case "editDot":
    case "editTie":
    case "editDelete":
    case "editBackspace":
    case "editInsert":
    case "editUndo":
    case "editRedo":
    case "editSharp":
    case "editFlat":
    case "editOctaveUp":
    case "editOctaveDown":
    case "editStringUp":
    case "editStringDown":
    case "editTriplet":
      e.preventDefault();
      editor.command(EDITOR_COMMANDS[action]);
      return;
    case "editSave": {
      // Not the browser's "Save page".
      e.preventDefault();
      const tab = activeScoreTab(tabs);
      if (tab) void saveNotes(tab.key);
      return;
    }
    case "editToggle":
      if (activeScoreTab(tabs) && (editor.editing() || canEditScore())) {
        e.preventDefault();
        toggleEditing();
      }
      return;
    case "editLeft":
    case "editRight":
    case "editUp":
    case "editDown":
    case "editBarLeft":
    case "editBarRight":
      e.preventDefault();
      editor.move(EDITOR_MOVES[action]);
      return;
    case "playPause":
      // Prevent page-scroll default (Space).
      e.preventDefault();
      tryPlayPause();
      return;
    case "jump":
      if (api.score) { e.preventDefault(); openJumpDialog(); }
      return;
    case "editInfo":
      if (canEditScore()) { e.preventDefault(); editCurrentScore(); }
      return;
    case "prevSection":
      e.preventDefault();
      prevSection();
      return;
    case "nextSection":
      e.preventDefault();
      nextSection();
      return;
    case "zoomIn":
      e.preventDefault();
      setZoomPct(currentZoomPct() + ZOOM_STEP);
      return;
    case "zoomOut":
      e.preventDefault();
      setZoomPct(currentZoomPct() - ZOOM_STEP);
      return;
    case "mode":
      e.preventDefault();
      cycleRenderingMode();
      return;
    case "fingering":
      e.preventDefault();
      toggleFingeringOverlay();
      return;
    case "repeats":
      e.preventDefault();
      toggleRepeatsOverlay();
      return;
    case "instrument":
      e.preventDefault();
      cycleInstrumentPref();
      return;
    case "game":
      e.preventDefault();
      setGameMode(!gameMode);
      return;
    case "timeline":
      if (api.score) {
        e.preventDefault();
        setTimelineOpen(!timelineOpen);
      }
      return;
    case "mixer":
      if (api.score) {
        e.preventDefault();
        setMixerOpen(!mixerOpen);
      }
      return;
    case "help":
      e.preventDefault();
      openSettings("keys");
      return;
    case "loop":
      e.preventDefault();
      setLooping(!api.isLooping);
      return;
    case "tapBar":
    case "tapUndo":
    case "tapRemove":
    case "tapLoop": {
      // The tap editor's keys, while it shows.
      const editor = audioSource.editor;
      if (!editor.shown()) return;
      e.preventDefault();
      if (action === "tapUndo") editor.undo();
      else if (action === "tapRemove") editor.remove();
      else if (action === "tapLoop") editor.loop();
      else if (!e.repeat) editor.tap();
      return;
    }
    case "metronome":
      e.preventDefault();
      toggleMetronome();
      return;
    case "setLoop":
      e.preventDefault();
      toggleLoopSelection();
      return;
    case "tempoDown":
      e.preventDefault();
      setSpeedByHand(speedPct - SPEED_STEP_PCT);
      return;
    case "tempoUp":
      e.preventDefault();
      setSpeedByHand(speedPct + SPEED_STEP_PCT);
      return;
    case null:
      return;
  }
});

// ── Edit mode (docs/Roadmap-editor.md): src/editorView.ts ────────────────────

const editModeBtn = document.getElementById("edit-mode-btn") as HTMLButtonElement;

const EDITOR_MOVES = {
  editLeft: "left",
  editRight: "right",
  editUp: "up",
  editDown: "down",
  editBarLeft: "barLeft",
  editBarRight: "barRight",
} as const satisfies Partial<Record<EditorAction, Direction>>;

const EDITOR_COMMANDS = {
  editRest: "rest",
  editDot: "dot",
  editTie: "tie",
  editDelete: "delete",
  editBackspace: "backspace",
  editInsert: "insert",
  editUndo: "undo",
  editRedo: "redo",
  editSharp: "sharp",
  editFlat: "flat",
  editOctaveUp: "octaveUp",
  editOctaveDown: "octaveDown",
  editStringUp: "stringUp",
  editStringDown: "stringDown",
  editTriplet: "triplet",
} as const satisfies Partial<Record<EditorAction, EditCommand>>;

const editDurationOutput = document.getElementById("edit-duration") as HTMLOutputElement;

/** What the toolbar says new notes get: their length, and the voice past the
 * first. */
const editStatus = { duration: 3, voice: 1 };

function showEditStatus(): void {
  const voice = editStatus.voice > 1 ? ` · ${t("editor.voice", { number: editStatus.voice })}` : "";
  editDurationOutput.textContent = `1/${2 ** (editStatus.duration - 1)}${voice}`;
}

/** The MIDI waits for a pause in the typing (making it stops the player). */
const EDIT_MIDI_DELAY_MS = 600;
let editMidiTimer: ReturnType<typeof setTimeout> | null = null;
/** Play once the edited score's MIDI is there. */
let playAfterEdit = false;

function rebuildEditedMidi(): void {
  if (editMidiTimer === null) return;
  clearTimeout(editMidiTimer);
  editMidiTimer = null;
  if (!api.score) return;
  mixerView.rebuild();
  instrumentScoreChanged(api.score);
}

/** The model changed from `bar` on: draw that, then play it. */
function scoreEdited(bar: number): void {
  const score = api.score;
  if (!score) return;
  applyChords(score);
  scalesView.notesChanged(false);
  refreshNoteEditsBar();
  renderInProgress = true;
  api.renderScore(score, api.tracks.map((track) => track.index), { reuseViewport: true, firstChangedMasterBar: bar });
  tickCacheStale = true;
  if (editMidiTimer !== null) clearTimeout(editMidiTimer);
  editMidiTimer = setTimeout(rebuildEditedMidi, EDIT_MIDI_DELAY_MS);
}

api.scoreLoaded.on(() => {
  if (editMidiTimer !== null) clearTimeout(editMidiTimer);
  editMidiTimer = null;
  playAfterEdit = false;
});

// After the mixer's own handler, which puts playback back where it was.
api.midiLoaded.on(() => {
  const beat = editor.beat();
  if (beat) followCursor(beat);
  if (!playAfterEdit) return;
  playAfterEdit = false;
  tryPlayPause();
});

/** Space plays from the cursor; a playing score is left alone. */
function followCursor(beat: alphaTab.model.Beat): void {
  if (playerPlaying || tickCacheStale || !api.tickCache) return;
  api.tickPosition = api.tickCache.getBeatStart(beat);
}

/** Transposing, chord shapes and removed bass change what's shown only: not
 * on a score being edited. */
function refusedWhileEditing(): boolean {
  if (!editingScore) return false;
  showToast("info", t("editor.viewOnly"), t("editor.viewOnly.detail"));
  return true;
}

const editor = initEditor({
  api,
  container: atContainer,
  changed: (editing) => {
    editingScore = editing;
    reflectToggle(editModeBtn, editing);
    editDurationOutput.hidden = !editing;
    applyScoreEngine();
  },
  showTracks: (indices) => {
    const score = api.score;
    if (!score) return;
    trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").forEach((checkbox) => {
      checkbox.checked = indices.includes(parseInt(checkbox.dataset.index ?? "-1", 10));
    });
    if (!sameTracks(api.tracks.map((track) => track.index), indices)) {
      renderShownTracks(inOrder(indices.map((index) => score.tracks[index]), trackOrder));
    }
  },
  moved: followCursor,
  history: () => {
    const tab = activeScoreTab(tabs);
    // None while they are being saved: what is sent is what is there.
    if (!tab || !api.score || tab.sessionId !== currentScoreId || tab.key === savingNotes) return null;
    let edits = editHistories.get(tab.key);
    if (!edits) {
      edits = { history: new EditHistory(), shape: shapeOf(api.score) };
      editHistories.set(tab.key, edits);
    }
    return edits.history;
  },
  edited: scoreEdited,
  sound: (beat) => {
    if (playerPlaying) return;
    try { api.playBeat(beat); }
    catch (err) { console.warn("[edit] the beat can't be played", err); }
  },
  refused: (why) => {
    if (why === "noStrings") showToast("info", t("editor.noStrings"), t("editor.noStrings.detail"));
    else if (why === "voices") showToast("info", t("editor.voices"), t("editor.voices.detail"));
    else if (why === "repeatedBar") showToast("info", t("editor.repeatedBar"), t("editor.repeatedBar.detail"));
    else showToast("info", t(`editor.${why}`));
  },
  duration: (index) => {
    editStatus.duration = index;
    showEditStatus();
  },
  voice: (number) => {
    editStatus.voice = number;
    showEditStatus();
  },
  maxVoices: () => maxVoices(currentScorePath ?? ""),
});

/** Enter or leave edit mode, on the track last pressed (else the first shown). */
function toggleEditing(): void {
  if (editor.editing()) {
    void requestLeaveEditing();
    return;
  }
  if (!scoreReady || !canEditScore() || api.tracks.length === 0) return;
  // Edits are made on the score as written.
  if (transposeSemitones !== 0 || bassRemovals.length > 0 || chordPicks.length > 0) {
    showToast("info", t("editor.asWritten"), t("editor.asWritten.detail"));
    return;
  }
  if (gameMode) setGameMode(false);
  const shown = api.tracks.map((track) => track.index);
  const track = rangeTrack !== null && shown.includes(rangeTrack) ? rangeTrack : shown[0];
  // Where playback is, when that's on the track.
  const beat = tickCacheStale ? null : api.tickCache?.findBeat(new Set([track]), api.tickPosition)?.beat ?? null;
  editor.enter(track, beat);
}

// ── Saving the note edits (docs/Roadmap-editor.md, phase 3) ──────────────────

/** The tab whose edits are being saved. */
let savingNotes: string | null = null;

const unsavedCount = (key: string): number => editHistories.get(key)?.history.ops.length ?? 0;

/** Show "Save notes (n)" while the open score has unsaved note edits. */
function refreshNoteEditsBar(): void {
  const count = editsOfScore()?.history.ops.length ?? 0;
  document.getElementById("note-edits-bar")!.hidden = count === 0;
  document.getElementById("note-edits-label")!.textContent = t("noteEdit.save", { count });
}

/** Write tab `key`'s edits into its file; whether they were. `leave`: edit
 * mode ends once saved; `reload: false`: the tab is closing. */
async function saveNotes(key: string, { leave = false, reload = true } = {}): Promise<boolean> {
  const tab = findTab(tabs, key);
  const edits = editHistories.get(key);
  if (!tab || tab.sessionId === null || !edits || unsavedCount(key) === 0 || savingNotes !== null) return false;
  editor.commit();
  savingNotes = key;
  try {
    const deps = {
      toast: (kind: "error", title: string, detail?: string) => showToast(kind, title, detail),
      parseError: (res: Response) => parseApiError(res),
    };
    const saved = await saveNoteEdits(deps, tab.sessionId, edits.history.savedOps);
    if (!saved) return false;
    // In the file now: not to be done again on the score it loads.
    editHistories.delete(key);
    refreshNoteEditsBar();
    showToast("success", t("noteEdit.done"), savedDetails(saved));
    if (leave) editor.leave();
    if (reload) reloadEdited(tab.sessionId);
    return true;
  } finally {
    savingNotes = null;
  }
}

/** Take the open score's note edits back: redo still has them. */
function discardNotes(): void {
  const edits = editsOfScore();
  if (!edits || !api.score || savingNotes !== null) return;
  editor.commit();
  const count = edits.history.ops.length;
  if (count === 0) return;
  while (edits.history.undo(api.score, api.settings));
  scoreEdited(0);
  showToast("info", t("noteEdit.discarded", { count }), t("noteEdit.discarded.detail"));
}

/** Leave edit mode, asking what becomes of unsaved edits first. */
async function requestLeaveEditing(): Promise<void> {
  const tab = activeScoreTab(tabs);
  const count = tab ? unsavedCount(tab.key) : 0;
  if (!tab || count === 0) {
    editor.leave();
    return;
  }
  const choice = await askUnsaved(t("noteEdit.unsaved.leave", { count }), true);
  if (choice === "stay") return;
  if (choice === "save") {
    await saveNotes(tab.key, { leave: true });
    return;
  }
  if (choice === "discard") discardNotes();
  editor.leave();
}

async function requestCloseScoreTab(key: string): Promise<void> {
  const tab = findTab(tabs, key);
  const count = unsavedCount(key);
  if (tab && count > 0) {
    const choice = await askUnsaved(t("noteEdit.unsaved.close", { name: tabLabel(tab), count }), false);
    if (choice === "stay") return;
    if (choice === "save" && !await saveNotes(key, { reload: false })) return;
  }
  closeScoreTab(key);
}

/** An edit moving the file's tracks would lose the waiting note edits. */
function refusedWithUnsavedNotes(): boolean {
  const tab = activeScoreTab(tabs);
  if (!tab || unsavedCount(tab.key) === 0) return false;
  showToast("info", t("noteEdit.pending"), t("noteEdit.pending.detail"));
  return true;
}

document.getElementById("note-edits-save")!.addEventListener("click", () => {
  const tab = activeScoreTab(tabs);
  if (tab) void saveNotes(tab.key);
});
document.getElementById("note-edits-discard")!.addEventListener("click", discardNotes);

// The browser asks before the page, and the edits with it, goes.
window.addEventListener("beforeunload", (event) => {
  if (![...editHistories.keys()].some((key) => unsavedCount(key) > 0)) return;
  event.preventDefault();
  event.returnValue = "";
});

editModeBtn.addEventListener("click", () => {
  toggleEditing();
  // The arrows and Space are the score's now, not the button's.
  editModeBtn.blur();
});

// ── Library page: folder browser and duplicate scan ──────────────────────────

const breadcrumbs      = document.getElementById("breadcrumbs")!;
const fileList         = document.getElementById("file-list")!;
// The listing and breadcrumb logic is in `browser.ts`; this renders it.

/** The folder the Library shows (the root until one is opened). */
let currentDir = "";

/** Bring the Library and Favorites up to date (when either is shown). */
function refreshLibrary(): void {
  void browseDir(currentDir);
  void refreshLibrarySearch();
  void refreshSavedLists();
  void refreshTags();
  void refreshBands();
  if (!addedPanel.hidden) void loadAdded();
}

async function browseDir(path: string): Promise<void> {
  try {
    const res = await fetch(filesUrl(path));
    if (!res.ok) {
      const err = await parseApiError(res);
      fileList.textContent = "Error loading directory";
      showToast("error", `Directory list failed: ${err.error}`, err.detail);
      return;
    }
    const data = await res.json() as Listing;
    currentDir = data.current;
    renderBreadcrumbs(data.current);
    renderFileList(data.entries);
  } catch (e) {
    fileList.textContent = "Failed to fetch file list";
    showToast("error", "Directory list failed", e instanceof Error ? e.message : String(e));
  }
}

function renderBreadcrumbs(current: string): void {
  breadcrumbs.innerHTML = "";
  for (const [index, crumb] of breadcrumbTrail(current).entries()) {
    if (index > 0) {
      const sep = document.createElement("span");
      sep.className = "breadcrumb-sep";
      sep.textContent = separatorOf(current);
      breadcrumbs.appendChild(sep);
    }
    const btn = document.createElement("button");
    btn.className = "breadcrumb-btn";
    btn.textContent = crumb.label;
    if (crumb.current) {
      btn.style.color = "var(--text-soft)";
      btn.style.cursor = "default";
    } else {
      btn.addEventListener("click", () => void browseDir(crumb.path));
    }
    breadcrumbs.appendChild(btn);
  }
}

/** The books of tunes shown unfolded. */
const openBooks = new Set<string>();

/** A file of several tunes: a row that unfolds into one per tune. */
function bookRow(entry: FileEntry, tunes: TuneEntry[]): HTMLElement[] {
  const btn = document.createElement("button");
  btn.className = "file-entry";
  const icon = document.createElement("span");
  icon.className = "file-entry-icon";
  const name = document.createElement("span");
  name.className = "file-entry-name";
  name.textContent = entry.name;
  name.title = displayPath(entry.path);
  const count = document.createElement("span");
  count.className = "file-entry-count";
  count.textContent = t("browse.tunes", { count: tunes.length });
  btn.append(icon, name, count);
  const row = document.createElement("div");
  row.className = "file-row";
  row.append(btn);

  const list = document.createElement("div");
  list.className = "book-tunes";
  const show = (open: boolean) => {
    btn.setAttribute("aria-expanded", String(open));
    icon.textContent = open ? "▾" : "▸";
    list.hidden = !open;
    // Built when first needed: a book can hold hundreds.
    if (open && list.childElementCount === 0) list.append(...tunes.map(tuneRow));
  };
  btn.addEventListener("click", () => {
    const open = !openBooks.has(entry.path);
    if (open) openBooks.add(entry.path);
    else openBooks.delete(entry.path);
    show(open);
  });
  show(openBooks.has(entry.path));
  return [row, list];
}

function tuneRow(tune: TuneEntry): HTMLDivElement {
  const btn = document.createElement("button");
  btn.className = "file-entry";
  const name = document.createElement("span");
  name.className = "file-entry-name";
  name.textContent = tuneLabel(tune);
  name.title = displayPath(tune.path);
  btn.append(name, tagChips(tagStore, tune.path));
  btn.addEventListener("click", () => void openFilePath(tune.path));
  const row = document.createElement("div");
  row.className = "file-row";
  row.append(btn, tagButton(tagStore, tune.path));
  if (userdataAvailable) row.append(buildStarButton(tune.path));
  return row;
}

function renderFileList(entries: FileEntry[]): void {
  fileList.innerHTML = "";
  // Books of tunes are not picked as a whole.
  browseFilesShown = entries.filter((entry) => !entry.is_dir && !entry.tunes).map((entry) => entry.path);
  if (entries.length === 0) {
    const p = document.createElement("p");
    p.style.cssText = "padding: 12px 14px; color: var(--text-faint); font-size: 0.8rem;";
    p.textContent = "(empty directory)";
    fileList.appendChild(p);
    return;
  }

  for (const entry of entries) {
    if (entry.tunes) {
      fileList.append(...bookRow(entry, entry.tunes));
      continue;
    }
    const btn = document.createElement("button");
    btn.className = "file-entry";

    const icon = document.createElement("span");
    icon.className = "file-entry-icon";
    icon.textContent = entryIcon(entry);

    const name = document.createElement("span");
    name.className = "file-entry-name";
    name.textContent = entry.name;
    name.title = displayPath(entry.path);

    btn.append(icon, name);
    if (!entry.is_dir) btn.append(tagChips(tagStore, entry.path));
    // Playing styles of an indexed score (one icon per style, the tooltip
    // naming the tracks).
    if (entry.tracks) {
      const styles = fileStyleIcons(entry.tracks, styleThreshold());
      if (styles.length > 0) btn.append(buildIconSpan("file-entry-styles", styles));
    }

    if (entry.is_dir) {
      btn.addEventListener("click", () => void browseDir(entry.path));
      const row = document.createElement("div");
      row.className = "file-row";
      row.append(btn, organizeButton(entry.path));
      fileList.appendChild(row);
    } else {
      btn.addEventListener("click", () => void openFilePath(entry.path));
      // A button can't hold another: the row holds both.
      const row = document.createElement("div");
      row.className = "file-row";
      row.append(rowCheckbox(browseSelection, entry.path), btn);
      row.append(editButton(t("meta.editOne"), () => editFiles([entry.path])), tagButton(tagStore, entry.path));
      if (userdataAvailable) row.append(buildStarButton(entry.path));
      fileList.appendChild(row);
    }
  }
}

/** Open the score at `path` on the server: its new session, `null` (with a
 * toast) when it can't be. */
async function openPathSession(path: string): Promise<{ id: string; name: string } | null> {
  showLoading("Opening file…");
  try {
    const res = await fetch("/api/score/open", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ path }),
    });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Open failed: ${err.error}`, err.detail);
      return null;
    }
    return await res.json() as { id: string; name: string };
  } catch (e) {
    showToast("error", "Open failed", e instanceof Error ? e.message : String(e));
    return null;
  } finally {
    hideLoading();
  }
}

/** Show the score at `path`: its tab when one is open, else in a new tab;
 * whether it's being shown. */
async function openFilePath(path: string): Promise<boolean> {
  const existing = findByPath(tabs, path);
  if (existing) {
    await switchTo({ kind: "score", key: existing.key });
    return true;
  }
  const session = await openPathSession(path);
  if (!session) return false;
  showToast("success", "File loaded", session.name);
  const opened = openScoreTab(tabs, { sessionId: session.id, path, title: session.name });
  await switchTo({ kind: "score", key: opened.tab.key }, opened.state);
  return true;
}

// ── Library duplicates (by song, from the index) ─────────────────────────────
// The texts are in `duplicates.ts`; this fetches the pages and renders them.
const dupFilter         = document.getElementById("dup-filter") as HTMLInputElement;
const dupThresholdInput = document.getElementById("dup-threshold-input") as HTMLInputElement;
const dupThresholdVal   = document.getElementById("dup-threshold-val")!;
const dupStatus         = document.getElementById("dup-status")!;
const dupNotHashed      = document.getElementById("dup-not-hashed")!;
const dupNotHashedText  = document.getElementById("dup-not-hashed-text")!;
const dupReindexBtn     = document.getElementById("dup-reindex") as HTMLButtonElement;
const dupUnavailable    = document.getElementById("dup-unavailable")!;
const dupResults        = document.getElementById("dup-results")!;
/** The page in flight: a newer one aborts it, and the server stops. */
const dupRequests = latestRequest();

dupThresholdInput.min = String(MIN_SIMILARITY);
dupThresholdInput.value = String(DEFAULT_SIMILARITY);
dupThresholdVal.textContent = thresholdText(DEFAULT_SIMILARITY);

/** Load the duplicates from `offset` (0: the first page, replacing those shown). */
async function loadDuplicates(offset: number): Promise<void> {
  const unavailable = indexStatus !== null && !indexStatus.enabled;
  dupUnavailable.hidden = !unavailable;
  if (unavailable) {
    dupRequests.cancel();
    dupStatus.textContent = "";
    dupNotHashed.hidden = true;
    dupResults.innerHTML = "";
    return;
  }
  const signal = dupRequests.next();
  if (offset === 0) dupStatus.textContent = t("dup.loading");
  const url = duplicatesUrl({
    text: dupFilter.value,
    threshold: parseFloat(dupThresholdInput.value),
    offset,
  });
  try {
    const res = await fetch(url, { signal });
    if (!res.ok) {
      const err = await parseApiError(res);
      if (res.status === 503) {
        dupUnavailable.hidden = false;
        dupStatus.textContent = "";
      } else {
        dupStatus.textContent = t("dup.failed");
        showToast("error", t("dup.failed"), err.detail ?? err.error);
      }
      return;
    }
    renderDuplicates(await res.json() as LibraryDuplicates, offset);
  } catch (e) {
    if ((e as Error).name === "AbortError") return;
    dupStatus.textContent = t("dup.failed");
    showToast("error", t("dup.failed"), e instanceof Error ? e.message : String(e));
  }
}

function renderDuplicates(data: LibraryDuplicates, offset: number): void {
  if (offset === 0) dupResults.innerHTML = "";
  dupResults.querySelector(".search-more")?.remove();
  dupStatus.textContent = totalText(data);
  dupNotHashed.hidden = data.not_hashed === 0;
  dupNotHashedText.textContent = notHashedText(data.not_hashed);
  for (const group of data.groups) dupResults.append(buildDuplicateGroup(group));
  const shown = offset + data.groups.length;
  if (shown < data.total && data.groups.length > 0) {
    const more = document.createElement("button");
    more.className = "search-more";
    more.textContent = moreText(shown, data.total);
    more.addEventListener("click", () => void loadDuplicates(shown));
    dupResults.append(more);
  }
}

/** A song's card: its notations (each with its files), then how they relate. */
function buildDuplicateGroup(group: DuplicateGroup): HTMLElement {
  const card = document.createElement("div");
  card.className = "dup-group";
  const header = document.createElement("div");
  header.className = "dup-group-header";
  const title = document.createElement("span");
  title.className = "dup-group-title";
  title.textContent = group.artist ? `${group.title} — ${group.artist}` : group.title;
  const summary = document.createElement("span");
  summary.className = "dup-group-summary";
  summary.textContent = groupSummary(group);
  header.append(title, summary);
  card.append(header);

  for (const [index, cluster] of group.clusters.entries()) {
    const block = document.createElement("div");
    block.className = "dup-cluster";
    const heading = document.createElement("div");
    heading.className = "dup-cluster-heading";
    heading.textContent = clusterHeading(index, cluster);
    block.append(heading);
    for (const copy of cluster.files) {
      const item = document.createElement("div");
      item.className = "dup-file-item";
      const name = document.createElement("button");
      name.type = "button";
      name.className = "dup-file-name";
      name.textContent = copy.name;
      name.title = displayPath(copy.path);
      name.addEventListener("click", () => void openFilePath(copy.path));

      const meta = document.createElement("div");
      meta.className = "dup-file-meta";
      const format = document.createElement("span");
      format.className = "dup-format";
      format.textContent = copyFormat(copy);
      const folder = document.createElement("span");
      folder.className = "dup-folder";
      folder.textContent = shownFolder(copy.path);
      folder.title = displayPath(copy.path);
      meta.append(format, folder);
      item.append(name, meta);

      const flags = copyFlags(copy, cluster);
      if (flags.length > 0) {
        const line = document.createElement("div");
        line.className = "dup-flags";
        for (const flag of flags) {
          const badge = document.createElement("span");
          badge.className = "dup-flag";
          badge.textContent = flag;
          line.append(badge);
        }
        item.append(line);
      }
      const credits = copyCredits(copy);
      const notes = notesLine(copy);
      if (credits || notes) {
        const line = document.createElement("div");
        line.className = "dup-credits";
        line.textContent = [credits, notes].filter(Boolean).join(" · ");
        line.title = [credits, copy.notes_text ?? ""].filter(Boolean).join("\n");
        item.append(line);
      }
      block.append(item);
    }
    card.append(block);
  }

  if (group.relations.length > 0) {
    const list = document.createElement("ul");
    list.className = "dup-relations";
    for (const relation of group.relations) {
      const entry = document.createElement("li");
      entry.className = `dup-relation dup-relation-${relation.kind}`;
      entry.textContent = relationText(relation);
      list.append(entry);
    }
    card.append(list);
  }
  return card;
}

const reloadDuplicates = debounce(() => void loadDuplicates(0), SEARCH_DEBOUNCE_MS);
dupFilter.addEventListener("input", () => reloadDuplicates.call());
dupThresholdInput.addEventListener("input", () => {
  dupThresholdVal.textContent = thresholdText(parseFloat(dupThresholdInput.value));
});
// A new threshold groups the library again (a second or two): on release.
dupThresholdInput.addEventListener("change", () => void loadDuplicates(0));
dupReindexBtn.addEventListener("click", () => {
  dupReindexBtn.disabled = true;
  void startIndexRun(false).finally(() => {
    dupReindexBtn.disabled = false;
    void loadDuplicates(0);
  });
});

// ── Library search (Part 10.3) ────────────────────────────────────────────────
const librarySearch = document.getElementById("library-search")!;
const searchInput   = document.getElementById("search-input") as HTMLInputElement;
const searchArtist  = document.getElementById("search-artist") as HTMLInputElement;
const searchAlbum   = document.getElementById("search-album") as HTMLInputElement;
const searchTuningMenu = document.getElementById("search-tuning-menu") as HTMLDetailsElement;
const searchTuningSummary = document.getElementById("search-tuning-summary")!;
const searchTuningList = document.getElementById("search-tuning-list")!;
const searchTempoRow = document.getElementById("search-tempo-row")!;
const searchTempoLabel = document.getElementById("search-tempo-label")!;
const searchTempoMin = document.getElementById("search-tempo-min") as HTMLInputElement;
const searchTempoMax = document.getElementById("search-tempo-max") as HTMLInputElement;
const searchFamily  = document.getElementById("search-family") as HTMLSelectElement;
const searchStrings = document.getElementById("search-strings") as HTMLSelectElement;
const searchEffort = document.getElementById("search-effort") as HTMLSelectElement;
const searchRangeRow = document.getElementById("search-range-row")!;
const searchRangeLabel = document.getElementById("search-range-label")!;
const searchRangeLow = document.getElementById("search-range-low") as HTMLSelectElement;
const searchRangeHigh = document.getElementById("search-range-high") as HTMLSelectElement;
const searchOctaveShift = document.getElementById("search-octave-shift") as HTMLInputElement;
const searchLyrics  = document.getElementById("search-lyrics") as HTMLSelectElement;
const searchGenre   = document.getElementById("search-genre") as HTMLInputElement;
const searchGenreField = document.getElementById("search-genre-field")!;
const searchArtistType = document.getElementById("search-artist-type") as HTMLSelectElement;
const searchCountry = document.getElementById("search-country") as HTMLSelectElement;
const searchGroup   = document.getElementById("search-group") as HTMLSelectElement;
const searchSongs   = document.getElementById("search-songs") as HTMLButtonElement;
const searchSort    = document.getElementById("search-sort") as HTMLSelectElement;
const searchFavorites = document.getElementById("search-favorites") as HTMLInputElement;
const searchFavoritesLabel = document.getElementById("search-favorites-label")!;
const searchNotes   = document.getElementById("search-notes") as HTMLInputElement;
const searchAnyKey  = document.getElementById("search-any-key") as HTMLInputElement;
const searchRun     = document.getElementById("search-run") as HTMLInputElement;
const searchMinRun  = document.getElementById("search-min-run") as HTMLInputElement;
const searchMinRunLabel = document.getElementById("search-min-run-label")!;
const searchMinBars = document.getElementById("search-min-bars") as HTMLInputElement;
const searchMinBarsLabel = document.getElementById("search-min-bars-label")!;
const searchPassagePending = document.getElementById("search-passage-pending")!;
const searchSortMatch = document.getElementById("search-sort-match") as HTMLOptionElement;
const searchPassageBox = document.getElementById("search-passage")!;
const searchPassageLabel = document.getElementById("search-passage-label")!;
const searchPassageFamily = document.getElementById("search-passage-family") as HTMLInputElement;
const searchPassageFamilyText = document.getElementById("search-passage-family-text")!;
const searchPassageClear = document.getElementById("search-passage-clear") as HTMLButtonElement;
/** The passage searched (Part 20.5): sent from a score's selection. */
let searchPassage: SearchPassage | null = null;
const searchTags    = new TagFilterMenu(
  document.getElementById("search-tag-menu") as HTMLDetailsElement,
  tagStore,
  () => onSearchChange(true),
);
const searchBands   = new BandFilterMenu(
  document.getElementById("search-band-menu") as HTMLDetailsElement,
  bandStore,
  () => onSearchChange(true),
);
const searchInfo    = document.getElementById("search-info")!;
const searchEffortPending = document.getElementById("search-effort-pending")!;
const searchResults = document.getElementById("search-results")!;

/** Each facet dropdown, the facet list filling it, and its placeholder.
 * (Artist and album are too many to list: suggested as typed.) */
const FACET_SELECTS: Array<[HTMLSelectElement, "families", string]> = [
  [searchFamily, "families", "Instrument"],
];
/** The MusicBrainz filters: shown once a match brings values for them.
 * (The genre too, a text field suggested from the facets: `facetGenres`.) */
const MATCH_SELECTS: Array<[HTMLSelectElement, "artist_types", string]> = [
  [searchArtistType, "artist_types", "Artist type"],
];
const SEARCH_SELECTS = [searchFamily, searchLyrics, searchArtistType, searchCountry];

/** The checked tunings (a track in any of them), remembered. */
let checkedTunings: string[] = parseSavedTunings(readPref(PREF_SEARCH_TUNINGS));
/** The tempo sliders' ends (the library's range); null until known. */
let tempoRange: { min: number; max: number } | null = null;

/** The tuning checklist: the library's tunings with their counts, and the
 * checked ones it no longer has (so they can be unchecked). */
function fillTunings(tunings: FacetCount[]): void {
  const listed = [...tunings];
  for (const name of checkedTunings) {
    if (!listed.some((facet) => facet.value === name)) listed.push({ value: name, count: 0 });
  }
  searchTuningList.replaceChildren(...listed.map((facet) => {
    const label = document.createElement("label");
    label.className = "search-tuning-item";
    const box = document.createElement("input");
    box.type = "checkbox";
    box.value = facet.value;
    box.checked = checkedTunings.includes(facet.value);
    box.addEventListener("change", () => {
      checkedTunings = box.checked
        ? [...checkedTunings, facet.value]
        : checkedTunings.filter((name) => name !== facet.value);
      onTuningsChange();
    });
    label.append(box, document.createTextNode(facetLabel(facet)));
    return label;
  }));
  if (listed.length === 0) searchTuningList.textContent = "No tuning indexed";
  showTunings();
}

function showTunings(): void {
  searchTuningSummary.textContent = tuningSummary(checkedTunings);
  searchTuningMenu.classList.toggle("has-active", checkedTunings.length > 0);
}

function onTuningsChange(): void {
  writePref(PREF_SEARCH_TUNINGS, JSON.stringify(checkedTunings));
  showTunings();
  onSearchChange(true);
}

/** The tempo filter the sliders set (none until the range is known). */
function currentTempo(): { tempo_min: number | null; tempo_max: number | null } {
  if (!tempoRange) return { tempo_min: null, tempo_max: null };
  return tempoFilter(Number(searchTempoMin.value), Number(searchTempoMax.value), tempoRange);
}

/** The sliders over the library's tempo range; a value kept when it still
 * fits. Hidden without any known tempo. */
function fillTempo(range: { min: number; max: number } | null | undefined): void {
  if (!range) {
    tempoRange = null;
    searchTempoRow.hidden = true;
    return;
  }
  const previous = currentTempo();
  const bounds = tempoBounds(range);
  tempoRange = bounds;
  for (const slider of [searchTempoMin, searchTempoMax]) {
    slider.min = String(bounds.min);
    slider.max = String(bounds.max);
  }
  const keep = (value: number | null, fallback: number): number =>
    value !== null && value >= bounds.min && value <= bounds.max ? value : fallback;
  searchTempoMin.value = String(keep(previous.tempo_min, bounds.min));
  searchTempoMax.value = String(keep(previous.tempo_max, bounds.max));
  searchTempoRow.hidden = false;
  showTempo();
}

function showTempo(): void {
  const { tempo_min, tempo_max } = currentTempo();
  searchTempoLabel.textContent = tempoLabel(tempo_min, tempo_max);
  searchTempoRow.classList.toggle("active", tempo_min !== null || tempo_max !== null);
}

for (const slider of [searchTempoMin, searchTempoMax]) {
  slider.addEventListener("input", () => {
    // The thumbs don't cross: the one moved stops at the other.
    if (Number(searchTempoMin.value) > Number(searchTempoMax.value)) {
      if (slider === searchTempoMin) searchTempoMin.value = searchTempoMax.value;
      else searchTempoMax.value = searchTempoMin.value;
    }
    showTempo();
    onSearchChange(false);
  });
}
document.getElementById("search-tuning-clear")!.addEventListener("click", () => {
  checkedTunings = [];
  for (const box of searchTuningList.querySelectorAll<HTMLInputElement>("input[type=checkbox]")) box.checked = false;
  onTuningsChange();
});
showTunings();

/** A select's value as a number; null when unset. */
function selectedNumber(select: HTMLSelectElement): number | null {
  return select.value === "" ? null : Number(select.value);
}

/** The instrument filters as set: strings, range, octave shift. */
function currentInstrument(): InstrumentFilter {
  return {
    max_strings: selectedNumber(searchStrings),
    range_low: selectedNumber(searchRangeLow),
    range_high: selectedNumber(searchRangeHigh),
    octave_shift: searchOctaveShift.checked,
    max_effort: parseEffortLevel(searchEffort.value),
  };
}

function showRange(): void {
  const { range_low, range_high } = currentInstrument();
  searchRangeLabel.textContent = rangeLabel(range_low, range_high);
  searchRangeRow.classList.toggle("active", range_low !== null || range_high !== null);
}

/** The strings and range choices, set to the remembered instrument. */
function initInstrumentFilters(): void {
  for (const count of STRING_CHOICES) searchStrings.append(new Option(`≤ ${count} strings`, String(count)));
  for (const level of EFFORT_LEVELS) searchEffort.append(new Option(effortFilterLabel(level), level));
  for (let midi = RANGE_LOWEST; midi <= RANGE_HIGHEST; midi++) {
    searchRangeLow.append(new Option(rangeChoiceLabel(midi), String(midi)));
    searchRangeHigh.append(new Option(rangeChoiceLabel(midi), String(midi)));
  }
  const saved = parseSavedInstrument(readPref(PREF_SEARCH_INSTRUMENT));
  // A remembered count no longer offered is added, so it shows.
  if (saved.max_strings !== null && !STRING_CHOICES.some((count) => count === saved.max_strings)) {
    searchStrings.append(new Option(`≤ ${saved.max_strings} strings`, String(saved.max_strings)));
  }
  searchStrings.value = saved.max_strings === null ? "" : String(saved.max_strings);
  searchRangeLow.value = saved.range_low === null ? "" : String(saved.range_low);
  searchRangeHigh.value = saved.range_high === null ? "" : String(saved.range_high);
  searchOctaveShift.checked = saved.octave_shift;
  searchEffort.value = saved.max_effort;
  showRange();
}

function onInstrumentChange(changed: HTMLElement): void {
  // The bounds don't cross: the other one follows the one changed.
  const low = selectedNumber(searchRangeLow);
  const high = selectedNumber(searchRangeHigh);
  if (low !== null && high !== null && low > high) {
    if (changed === searchRangeLow) searchRangeHigh.value = searchRangeLow.value;
    else searchRangeLow.value = searchRangeHigh.value;
  }
  const instrument = currentInstrument();
  writePref(PREF_SEARCH_INSTRUMENT, JSON.stringify(instrument));
  showRange();
  // The octave shift changes nothing without a bound.
  if (changed === searchOctaveShift && instrument.range_low === null && instrument.range_high === null) return;
  onSearchChange(true);
}

initInstrumentFilters();
for (const field of [searchStrings, searchEffort, searchRangeLow, searchRangeHigh, searchOctaveShift]) {
  field.addEventListener("change", () => onInstrumentChange(field));
}

/** Artist and album suggestions; albums of the artist, when one is set. */
async function loadSuggestions(field: "artist" | "album", text: string, signal: AbortSignal): Promise<FacetCount[]> {
  const res = await fetch(`/api/search/suggest?${suggestQueryString(field, text, readSearchState())}`, { signal });
  return res.ok ? await res.json() as FacetCount[] : [];
}

const artistSuggest = attachSuggest({
  input: searchArtist,
  list: document.getElementById("search-artist-list") as HTMLUListElement,
  load: (text, signal) => loadSuggestions("artist", text, signal),
  onChange: (immediate) => onSearchChange(immediate),
});
/** Every genre under the root with its files (the facets'), suggested as
 * the genre is typed: few enough to filter here. */
let facetGenres: FacetCount[] = [];
const genreSuggest = attachSuggest({
  input: searchGenre,
  list: document.getElementById("search-genre-list") as HTMLUListElement,
  load: (text) => Promise.resolve(genreSuggestions(facetGenres, text)),
  onChange: (immediate) => onSearchChange(immediate),
});
const albumSuggest = attachSuggest({
  input: searchAlbum,
  list: document.getElementById("search-album-list") as HTMLUListElement,
  load: (text, signal) => loadSuggestions("album", text, signal),
  onChange: (immediate) => onSearchChange(immediate),
});

/** The last index status fetched (`null` until then, or when it failed). */
let indexStatus: IndexStatus | null = null;
/** Bumped by every search, so a slow answer to an older one is ignored. */
let searchSeq = 0;
/** The search in flight: a newer one (or none) aborts it, and the server
 * stops its query. */
const searchRequests = latestRequest();

function readSearchState(): SearchState {
  const lyrics = searchLyrics.value;
  // "band:Foxes" and "ambiance:calm" typed are filters, next to those picked.
  const banded = parseBandWords(searchInput.value, bandStore.catalog, BAND_WORDS);
  const typed = parseTagWords(banded.text, tagStore.catalog);
  const tags = tagQuery(tagStore.catalog, searchTags.filter, typed.words);
  return {
    q: typed.text,
    artist: searchArtist.value,
    artist_exact: artistSuggest.isPicked(),
    album: searchAlbum.value,
    album_exact: albumSuggest.isPicked(),
    artist_ref: searchOwner === "artist" && openArtist ? openArtist.key : "",
    tunings: checkedTunings,
    ...currentTempo(),
    family: searchFamily.value,
    ...currentInstrument(),
    has_lyrics: lyrics === "true" || lyrics === "false" ? lyrics : "",
    genre: searchGenre.value,
    genre_exact: genreSuggest.isPicked(),
    artist_type: searchArtistType.value,
    country: searchCountry.value,
    favorite: searchFavorites.checked,
    tags: tags.all,
    without_tags: tags.none,
    bands: bandQuery(searchBands.filter, banded.words),
    notes: searchNotes.value,
    any_key: searchAnyKey.checked,
    run: searchRun.checked,
    min_run: clampMinRun(searchMinRun.valueAsNumber),
    min_bars: clampMinBars(searchMinBars.valueAsNumber),
    passage: searchPassage,
    group: parseGroupBy(searchGroup.value),
    songs: searchSongs.getAttribute("aria-pressed") === "true",
    sort: parseSearchSort(searchSort.value),
  };
}

async function fetchIndexStatus(): Promise<IndexStatus | null> {
  try {
    const res = await fetch("/api/index/status");
    return res.ok ? await res.json() as IndexStatus : null;
  } catch {
    return null;
  }
}

/** What the info line says while no search is active. */
function searchIdleHint(): string {
  if (!indexStatus?.enabled) return "";
  if (indexStatus.last_run === null && indexStatus.files === 0) {
    return "Library not indexed yet — Settings ⚙ › Re-index";
  }
  return `${formatCount(indexStatus.files)} files indexed`;
}

/** Show the search box if the server has an index; re-run an active search. */
async function refreshLibrarySearch(): Promise<void> {
  indexStatus = await fetchIndexStatus();
  librarySearch.hidden = !indexStatus?.enabled;
  document.getElementById("search-unavailable")!.hidden = indexStatus?.enabled === true;
  if (!indexStatus?.enabled) {
    showDirectoryListing();
    return;
  }
  await loadFacets();
  if (isSearchActive(readSearchState())) void runSearch(0);
  else showDirectoryListing();
}

function fillFacet(select: HTMLSelectElement, values: FacetCount[], placeholder: string): void {
  fillOptions(select, values.map((facet) => ({ value: facet.value, label: facetLabel(facet) })), placeholder);
}

function fillOptions(select: HTMLSelectElement, options: FacetOption[], placeholder: string): void {
  const current = select.value;
  select.innerHTML = "";
  select.append(new Option(placeholder, ""));
  for (const option of options) select.append(new Option(option.label, option.value));
  // A choice that no longer exists is dropped rather than kept invisibly.
  select.value = options.some((option) => option.value === current) ? current : "";
}

async function loadFacets(): Promise<void> {
  try {
    const res = await fetch("/api/search/facets");
    if (!res.ok) return;
    const facets = await res.json() as Facets;
    for (const [select, key, placeholder] of FACET_SELECTS) fillFacet(select, facets[key] ?? [], placeholder);
    fillTunings(facets.tunings ?? []);
    fillTempo(facets.tempo);
    facetGenres = facets.genres ?? [];
    searchGenreField.hidden = facetGenres.length === 0;
    for (const [select, key, placeholder] of MATCH_SELECTS) {
      fillFacet(select, facets[key] ?? [], placeholder);
      select.hidden = (facets[key] ?? []).length === 0;
    }
    fillOptions(searchCountry, countryOptions(facets.countries ?? []), "Country");
    searchCountry.hidden = (facets.countries ?? []).length === 0;
    markActiveFilters();
  } catch {
    // Facets are a convenience: the text search still works without them.
  }
}

function markActiveFilters(): void {
  for (const field of [...SEARCH_SELECTS, searchStrings, searchEffort, searchRangeLow, searchRangeHigh, searchArtist, searchAlbum, searchGenre]) {
    field.classList.toggle("active", field.value.trim() !== "");
  }
  searchNotes.classList.toggle("invalid", notesProblem(searchNotes.value) !== null);
}

/** No search active: an empty result list and the idle hint. (The name is
 * from when results replaced the folder listing in one dialog.) */
function showDirectoryListing(): void {
  searchResults.hidden = true;
  searchResults.innerHTML = "";
  searchInfo.textContent = searchIdleHint();
  showEffortPending(undefined);
}

/** With the effort filter or sort: the files still rated by an older
 * effort model (until the next run); `undefined` hides the note. */
function showEffortPending(pending: number | undefined): void {
  const shown = pending !== undefined && pending > 0;
  searchEffortPending.hidden = !shown;
  searchEffortPending.textContent = shown ? t("search.effortPending", { count: formatCount(pending) }) : "";
}

const debouncedSearch = debounce(() => void runSearch(0), SEARCH_DEBOUNCE_MS);

/** Typing waits for a pause; a picked filter searches at once. */
function onSearchChange(immediate: boolean): void {
  markActiveFilters();
  if (!isSearchActive(readSearchState())) {
    debouncedSearch.cancel();
    searchSeq += 1;
    searchRequests.cancel();
    showDirectoryListing();
    return;
  }
  if (immediate) {
    debouncedSearch.cancel();
    void runSearch(0);
  } else {
    debouncedSearch.call();
  }
}

/** The search whose results are listed. */
let shownSearch = "";

async function runSearch(offset: number): Promise<void> {
  const state = readSearchState();
  if (!isSearchActive(state)) {
    showDirectoryListing();
    return;
  }
  searchSeq += 1;
  const signal = searchRequests.next();
  // Half-typed notes ("C") wait for more instead of asking the server.
  const problem = state.passage ? null : notesProblem(state.notes, state.run);
  if (problem) {
    searchInfo.textContent = `Notes: ${problem}`;
    return;
  }
  const seq = searchSeq;
  if (offset === 0) searchInfo.textContent = "Searching…";
  try {
    const res = await fetch(`/api/search?${searchQueryString(state, offset)}`, { signal });
    if (seq !== searchSeq) return;
    if (!res.ok) {
      const err = await parseApiError(res);
      searchInfo.textContent = `Search failed: ${err.error}`;
      showToast("error", `Search failed: ${err.error}`, err.detail);
      return;
    }
    const data = await res.json() as SearchResults;
    if (seq !== searchSeq) return;
    // A new search starts at the top, its groups open; the same one run
    // again (back on the Library tab) keeps its place and folds.
    const query = searchQueryString(state);
    const fresh = offset === 0 && query !== shownSearch;
    if (fresh) foldedSearchGroups.clear();
    renderSearchResults(data, offset);
    if (offset === 0) showBarsPending(data.bars_pending);
    if (offset === 0) showEffortPending(data.effort_pending);
    if (offset === 0) {
      if (fresh) searchResults.scrollTop = 0;
      shownSearch = query;
    }
  } catch (e) {
    if (seq !== searchSeq) return;
    searchInfo.textContent = "Search failed";
    showToast("error", "Search failed", e instanceof Error ? e.message : String(e));
  }
}

/** The search's folded groups, and the last group shown (a next page
 * continues it). */
const foldedSearchGroups = new Set<string>();
let lastSearchGroup: { key: string; body: HTMLElement } | null = null;

function renderSearchResults(data: SearchResults, offset: number): void {
  searchResults.hidden = false;
  if (offset === 0) {
    searchResults.innerHTML = "";
    lastSearchGroup = null;
  }
  searchResults.querySelector(".search-more")?.remove();
  searchInfo.textContent = formatResultCount(data.total);
  const group = parseGroupBy(searchGroup.value);
  // Files, or by song: files (a song found once) and song lines.
  const rows = pageRows(data);
  if (group === "none") {
    for (const row of rows) appendSearchRow(searchResults, row);
  } else {
    const counts = new Map((data.groups ?? []).map((entry) => [entry.key, entry.count]));
    // Each group under the name most of its files write.
    const names = new Map((data.groups ?? []).map((entry) => [entry.key, entry.name]));
    for (const chunk of chunkGroups(rows, group, names)) {
      let body = lastSearchGroup?.key === chunk.key ? lastSearchGroup.body : null;
      if (!body) {
        // An artist's group can pin them (who its first file says they are).
        const first = chunk.items.find((row) => row.kind === "file" && row.artist_ref);
        const artist = group === "artist" && userdataAvailable && first?.kind === "file" ? first.artist_ref : null;
        const pin = artist ? buildPinButton(artist) : undefined;
        const label = chunk.label || untaggedLabel(group);
        // ✎ edits the whole group (a misspelt artist), not only its rows shown.
        const edit = editButton(t("select.editGroup", { group: label }), () => void editSearchGroup(chunk.key));
        const section = buildGroupSection(
          chunk.key,
          label,
          counts.get(chunk.key) ?? chunk.items.length,
          foldedSearchGroups,
          groupExtras(pin, edit),
        );
        searchResults.append(section.element);
        body = section.body;
      }
      for (const row of chunk.items) appendSearchRow(body, row);
      lastSearchGroup = { key: chunk.key, body };
    }
  }
  const shown = offset + rows.length;
  if (shown < data.total && rows.length > 0) {
    const more = document.createElement("button");
    more.className = "search-more";
    more.textContent = `Show more (${formatCount(shown)} of ${formatCount(data.total)})`;
    more.addEventListener("click", () => void runSearch(shown));
    searchResults.append(more);
  }
}

/** A row of the results in `list`: a file, or a song line (its versions
 * open under it). */
function appendSearchRow(list: HTMLElement, row: SearchRow): void {
  if (row.kind === "song") list.append(...buildSongLine(row));
  else list.append(buildSearchHit(row));
}

/** A song found in several files: its line (title, artist, year, length,
 * how many versions) and, under it, its versions once opened. */
function buildSongLine(song: SongRow): [HTMLElement, HTMLElement] {
  const wrapper = document.createElement("div");
  wrapper.className = "search-row song-row";
  const button = document.createElement("button");
  button.className = "search-hit song-hit";
  button.setAttribute("aria-expanded", "false");
  button.title = t("search.versions.open", { song: song.title });

  const head = document.createElement("div");
  head.className = "search-hit-head";
  const arrow = document.createElement("span");
  arrow.className = "song-arrow";
  arrow.setAttribute("aria-hidden", "true");
  arrow.textContent = "▸";
  const title = document.createElement("span");
  title.className = "search-hit-title";
  title.textContent = song.title;
  const count = document.createElement("span");
  count.className = "song-count";
  count.textContent = song.versions === song.total_versions
    ? t("search.versions", { count: song.versions })
    : t("search.versionsOf", { found: song.versions, count: song.total_versions });
  head.append(arrow, title, count);
  const sub = document.createElement("div");
  sub.className = "search-hit-sub";
  sub.textContent = songSubtitle(song);
  button.append(head, sub);
  // Checking a song checks all its versions (those the search finds).
  const check = document.createElement("input");
  check.type = "checkbox";
  check.className = "row-check";
  check.setAttribute("aria-label", t("select.song", { song: song.title }));
  check.addEventListener("click", (event) => event.stopPropagation());
  check.addEventListener("change", () => {
    const on = check.checked;
    void songVersionPaths(song).then((paths) => {
      if (on) searchSelection.addAll(paths);
      else searchSelection.removeAll(paths);
    });
  });
  const edit = editButton(t("select.editSong", { song: song.title }), () => {
    void songVersionPaths(song).then(editFiles);
  });
  wrapper.append(check, rowCover(song.cover), button, edit);

  const versions = document.createElement("div");
  versions.className = "song-versions";
  versions.hidden = true;
  let loaded = false;
  button.addEventListener("click", () => {
    const open = versions.hidden;
    versions.hidden = !open;
    button.setAttribute("aria-expanded", String(open));
    arrow.textContent = open ? "▾" : "▸";
    if (open && !loaded) {
      loaded = true;
      void loadSongVersions(song, versions);
    }
  });
  return [wrapper, versions];
}

/** The versions of `song` the shown search finds, as file rows in `list`. */
async function loadSongVersions(song: SongRow, list: HTMLElement): Promise<void> {
  list.textContent = "…";
  try {
    const res = await fetch(`/api/search?${songVersionsQueryString(readSearchState(), song.key)}`);
    if (!res.ok) throw new Error((await parseApiError(res)).error);
    const data = await res.json() as SearchResults;
    list.textContent = "";
    for (const hit of data.results) list.append(buildSearchHit(hit));
  } catch (e) {
    list.textContent = "";
    showToast("error", t("search.versionsFailed"), e instanceof Error ? e.message : String(e));
  }
}

/** The file's format as a tag ("GP5", "GP7+", "MSCZ"), its tooltip naming
 * the format and what it leaves unread. */
function buildFormatTag(hit: SearchHit): HTMLSpanElement {
  const { tag, name } = formatInfo(hit.format);
  const span = document.createElement("span");
  span.className = "search-hit-format";
  span.textContent = tag;
  const lines = [t("search.format.title", { name, extension: hit.format.toLowerCase() })];
  if (lyricsUnread(hit)) lines.push(t("search.format.lyricsUnread"));
  span.title = lines.join("\n");
  return span;
}

/** A result row: the hit (opens it) and its star; its checkbox in
 * `selection` (the list's). */
function buildSearchHit(hit: SearchHit, selection: Selection = searchSelection): HTMLElement {
  favoritePaths = withFavorite(favoritePaths, hit.path, hit.favorite);
  const wrapper = document.createElement("div");
  wrapper.className = "search-row";
  wrapper.append(rowCheckbox(selection, hit.path), rowCover(hit.cover), buildSearchHitButton(hit));
  if (userdataAvailable && hit.artist_ref) wrapper.append(buildPinButton(hit.artist_ref));
  wrapper.append(editButton(t("meta.editOne"), () => editFiles([hit.path])), tagButton(tagStore, hit.path));
  if (userdataAvailable) wrapper.append(buildStarButton(hit.path));
  return wrapper;
}

function buildSearchHitButton(hit: SearchHit): HTMLButtonElement {
  const row = document.createElement("button");
  row.className = "search-hit";
  row.title = hitTooltip(hit);

  const head = document.createElement("div");
  head.className = "search-hit-head";
  const title = document.createElement("span");
  title.className = "search-hit-title";
  title.textContent = hitTitle(hit);
  head.append(title, buildIconSpan("search-hit-icons", hitIcons(hit.tracks, styleThreshold())));
  const efforts = buildEffortBadges("search-hit-efforts", hitEffortBadges(hit.tracks));
  if (efforts) head.append(efforts);
  head.append(buildFormatTag(hit));
  row.append(head);

  const sub = document.createElement("div");
  sub.className = "search-hit-sub";
  sub.textContent = hitSubtitle(hit) || shownFolder(hit.path);
  row.append(sub, tagChips(tagStore, hit.path));
  if (hit.mood) {
    const mood = document.createElement("div");
    mood.className = "mood-strip";
    mood.title = t("mood.title");
    mood.style.backgroundImage = moodGradient(moodSlices(hit.mood));
    row.append(mood);
  }

  if (hit.snippet) {
    const snippet = document.createElement("div");
    snippet.className = "search-hit-snippet";
    for (const segment of snippetSegments(hit.snippet)) {
      if (segment.match) {
        const mark = document.createElement("mark");
        mark.textContent = segment.text;
        snippet.append(mark);
      } else {
        snippet.append(document.createTextNode(segment.text));
      }
    }
    row.append(snippet);
  }

  const matches = namedNoteMatches(hit);
  if (matches.length > 0) {
    // Each match opens the file at its bars, looped (like a lick).
    const notes = document.createElement("div");
    notes.className = "search-hit-notes";
    notes.append(document.createTextNode(t(isBarsPassage(searchPassage) ? "search.hit.barsLabel" : "search.hit.notes")));
    matches.forEach((found, index) => {
      if (index > 0) notes.append(document.createTextNode(", "));
      const button = document.createElement("button");
      button.type = "button";
      button.className = "search-hit-match";
      button.textContent = noteMatchText(found);
      button.title = t("search.hit.open");
      button.addEventListener("click", (event) => {
        event.stopPropagation();
        void openLick({ path: hit.path, track: found.track, first_bar: found.bar - 1, last_bar: found.last_bar - 1 });
      });
      notes.append(button);
    });
    row.append(notes);
  }

  row.addEventListener("click", () => void openFilePath(hit.path));
  return row;
}

searchInput.addEventListener("input", () => onSearchChange(false));
searchInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter") onSearchChange(true);
});
for (const select of SEARCH_SELECTS) select.addEventListener("change", () => onSearchChange(true));
searchGroup.value = parseGroupBy(readPref(PREF_SEARCH_GROUP));
searchGroup.addEventListener("change", () => {
  // The artist view's grouping is its own (by album to start with).
  if (searchOwner === "library") writePref(PREF_SEARCH_GROUP, searchGroup.value);
  // Not a filter: an active search is sorted again, the folds forgotten.
  if (isSearchActive(readSearchState())) void runSearch(0);
});
// A row per song: a song found in several files is one line, opened on
// click (not a filter: an active search is listed again).
function showSongsToggle(on: boolean): void {
  searchSongs.setAttribute("aria-pressed", String(on));
  searchSongs.classList.toggle("active", on);
}
showSongsToggle(readPref(PREF_SEARCH_SONGS) === "true");
searchSongs.addEventListener("click", () => {
  const on = searchSongs.getAttribute("aria-pressed") !== "true";
  showSongsToggle(on);
  writePref(PREF_SEARCH_SONGS, String(on));
  // Without a row per song there are no versions to sort by.
  if (!on && isVersionSort(parseSearchSort(searchSort.value))) setSearchSort("");
  if (isSearchActive(readSearchState())) void runSearch(0);
});
// The order inside the groups (not a filter); each place keeps its own, the
// library's across reloads. A version sort needs a row per song: it turns
// "Songs" on.
function setSearchSort(sort: SearchSort): void {
  searchSort.value = sort;
  if (searchOwner === "library") writePref(PREF_SEARCH_SORT, sort);
}
searchSort.value = parseSearchSort(readPref(PREF_SEARCH_SORT));
if (isVersionSort(parseSearchSort(searchSort.value)) && searchSongs.getAttribute("aria-pressed") !== "true") {
  searchSort.value = "";
}
searchSort.addEventListener("change", () => {
  const sort = parseSearchSort(searchSort.value);
  setSearchSort(sort);
  if (isVersionSort(sort) && searchSongs.getAttribute("aria-pressed") !== "true") {
    showSongsToggle(true);
    writePref(PREF_SEARCH_SONGS, "true");
  }
  if (isSearchActive(readSearchState())) void runSearch(0);
});
searchFavorites.addEventListener("change", () => onSearchChange(true));
searchNotes.addEventListener("input", () => onSearchChange(false));
searchNotes.addEventListener("keydown", (event) => {
  if (event.key === "Enter") onSearchChange(true);
});
// "Any key" changes nothing until notes are typed.
searchAnyKey.addEventListener("change", () => {
  if (searchNotes.value.trim() !== "" || searchPassage) onSearchChange(true);
});

// ── Passage and longest-run search (Part 20.5) ───────────────────────────────
// A passage from a score's selection (selection menu › Find this passage…)
// shows as a chip; typed notes can be searched the same way ("Longest
// run"). Both find the tracks sharing the longest run of notes, at least
// "≥ N notes", sorted by it ("Sort: longest match", picked when it starts).

/** "Lead · bar 12" or "Lead · bars 12–14 · 14 of 20 notes" (by exact
 * bars: "3 of 4 bars"). */
function noteMatchText(found: NamedNoteMatch): string {
  const bars = found.last_bar > found.bar
    ? t("search.hit.bars", { first: found.bar, last: found.last_bar })
    : t("search.hit.bar", { bar: found.bar });
  const runKey = isBarsPassage(searchPassage) ? "search.hit.runBars" : "search.hit.run";
  const run = found.run !== undefined && found.of !== undefined
    ? ` · ${t(runKey, { run: found.run, of: found.of })}`
    : "";
  return `${found.name} · ${bars}${run}`;
}

/** The chip, the shortest run and the sort for the current search: the
 * longest-match sort is offered (and picked when the search starts) with
 * a run search only. */
function refreshRunControls(): void {
  const state = readSearchState();
  const running = isRunSearch(state);
  const byBars = isBarsPassage(searchPassage);
  searchMinRunLabel.hidden = !running || byBars;
  searchMinBarsLabel.hidden = !running || !byBars;
  searchRun.disabled = searchPassage !== null;
  searchRun.checked = searchRun.checked || searchPassage !== null;
  searchSortMatch.hidden = !running;
  const sort = parseSearchSort(searchSort.value);
  if (running && sort === "" && !runSortPicked) setSearchSort("match");
  if (!running && sort === "match") setSearchSort("");
  runSortPicked = running;
  if (searchPassage) {
    searchPassageFamily.checked = searchFamily.value === searchPassage.family;
  }
}
/** The sort was set for the run search going on (not again until it ends). */
let runSortPicked = false;

function showSearchPassage(passage: SearchPassage | null): void {
  searchPassage = passage;
  searchPassageBox.hidden = passage === null;
  showBarsPending(undefined);
  if (passage) {
    const key = isBarsPassage(passage) ? "search.passage.bars" : "search.passage";
    searchPassageLabel.textContent = t(key, { label: passage.label, notes: passage.notes });
    searchPassageLabel.title = searchPassageLabel.textContent;
    searchPassageFamilyText.textContent = t("search.passage.family", { family: passage.family });
  }
  refreshRunControls();
}

searchRun.addEventListener("change", () => {
  refreshRunControls();
  if (searchNotes.value.trim() !== "") onSearchChange(true);
});
searchMinRun.addEventListener("change", () => {
  searchMinRun.value = String(clampMinRun(searchMinRun.valueAsNumber));
  if (isRunSearch(readSearchState())) onSearchChange(true);
});
searchMinBars.addEventListener("change", () => {
  searchMinBars.value = String(clampMinBars(searchMinBars.valueAsNumber));
  if (isBarsPassage(searchPassage)) onSearchChange(true);
});

/** By exact bars: the files not searched yet (their bars aren't in the
 * index until the next run), on the chip; `undefined` hides it. */
function showBarsPending(pending: number | undefined): void {
  const shown = pending !== undefined && pending > 0 && isBarsPassage(searchPassage);
  searchPassagePending.hidden = !shown;
  searchPassagePending.textContent = shown ? t("search.passage.pending", { count: formatCount(pending) }) : "";
}
searchNotes.addEventListener("input", () => {
  // Typed notes take over from a passage.
  if (searchPassage && searchNotes.value.trim() !== "") showSearchPassage(null);
  refreshRunControls();
});
searchPassageClear.addEventListener("click", () => {
  showSearchPassage(null);
  searchRun.checked = false;
  refreshRunControls();
  onSearchChange(true);
});
searchPassageFamily.addEventListener("change", () => {
  if (!searchPassage) return;
  searchFamily.value = searchPassageFamily.checked ? searchPassage.family : "";
  onSearchChange(true);
});
searchFamily.addEventListener("change", refreshRunControls);

/** Search Library › Search for `passage`: the chip set, typed notes
 * cleared, sorted by longest match. */
function searchForPassage(passage: SearchPassage): void {
  void switchTo(LIBRARY);
  showPanel(libraryPage, "search");
  placeSearch(false, false);
  searchNotes.value = "";
  runSortPicked = false;
  showSearchPassage(passage);
  onSearchChange(true);
  librarySearch.scrollIntoView({ block: "nearest" });
}

// ── Favorites and recent files ────────────────────────────────────────────────
const userdataUnavailable = document.getElementById("userdata-unavailable")!;
const favoritesList    = document.getElementById("favorites-list")!;
const favoritesCount   = document.getElementById("favorites-count")!;
const favoritesSearch  = document.getElementById("favorites-search")!;
const favoritesSearchInput = document.getElementById("favorites-search-input") as HTMLInputElement;
const favoritesGroup   = document.getElementById("favorites-group") as HTMLSelectElement;
const favoritesTags    = new TagFilterMenu(
  document.getElementById("favorites-tag-menu") as HTMLDetailsElement,
  tagStore,
  () => renderFavoritesAndLicks(),
);
const favoritesBands   = new BandFilterMenu(
  document.getElementById("favorites-band-menu") as HTMLDetailsElement,
  bandStore,
  () => renderFavoritesAndLicks(),
);
/** The folded groups of each Favorites list (all open when the grouping changes). */
const foldedFavoriteGroups = new Set<string>();
const foldedLickGroups = new Set<string>();
const recentsList      = document.getElementById("recents-list")!;
const recentsCount     = document.getElementById("recents-count")!;
const recentsClear     = document.getElementById("recents-clear") as HTMLButtonElement;
const favoriteBtn      = document.getElementById("favorite-btn") as HTMLButtonElement;

let favorites: FavoriteView[] = [];
/** The favorite paths known to the page, for every ☆/★ toggle. */
let favoritePaths = new Set<string>();
/** The server has the favorites database (`false` until it answered). */
let userdataAvailable = false;
/** The open score's path (from `/info`); `null` for an upload. */
let currentScorePath: string | null = null;

function applyStarLook(button: HTMLButtonElement, favorite: boolean): void {
  const look = starLook(favorite);
  button.textContent = look.glyph;
  button.title = look.label;
  button.setAttribute("aria-label", look.label);
  button.setAttribute("aria-pressed", String(look.pressed));
}

/** A ☆/★ toggle for `path`; every toggle of a path is kept in step. */
function buildStarButton(path: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.className = "star-btn";
  button.dataset.path = path;
  applyStarLook(button, favoritePaths.has(path));
  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    void toggleFavorite(path);
  });
  return button;
}

function updateScoreStar(): void {
  updateScoreTags();
  updateScoreBand();
  // Saving a lick depends on the same two things.
  updateLickSave();
  if (!userdataAvailable || !scoreReady) {
    favoriteBtn.hidden = true;
    return;
  }
  const look = scoreStar(currentScorePath, currentScorePath !== null && favoritePaths.has(currentScorePath));
  favoriteBtn.hidden = false;
  favoriteBtn.disabled = look.disabled;
  favoriteBtn.textContent = look.glyph;
  favoriteBtn.title = look.label;
  favoriteBtn.setAttribute("aria-label", look.label);
  favoriteBtn.setAttribute("aria-pressed", String(look.pressed));
}

/** Bring every toggle (lists, rows, toolbar) in line with `favoritePaths`. */
function refreshStars(): void {
  document.querySelectorAll<HTMLButtonElement>(".star-btn[data-path]").forEach((button) => {
    applyStarLook(button, favoritePaths.has(button.dataset.path ?? ""));
  });
  // An unstarred score has no favorite track left (the server forgot them).
  if (currentScorePath && !favoritePaths.has(currentScorePath)) currentFavoriteTracks = [];
  updateScoreStar();
  refreshTrackStars();
}

// ── Favorite tracks (★ in the Tracks sidebar) ────────────────────────────────
// Starring a track stars its score; a fresh open of the score (a new tab)
// shows only its first favorite track, like a lick.

/** The open score's favorite tracks (from `/info`), in track order. */
let currentFavoriteTracks: FavoriteTrack[] = [];
/** The tab being loaded is a fresh open (no tracks remembered, no lick):
 * its favorite track shows once `/info` tells it. */
let favoriteTrackPending = false;

/** A track's ★ toggle (shown once the score is known to be a disk file). */
function buildTrackStar(index: number, name: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "track-star";
  button.dataset.index = String(index);
  button.dataset.name = name;
  button.hidden = true;
  button.addEventListener("click", (event) => {
    // Inside the track's label: not a click on its checkbox.
    event.preventDefault();
    event.stopPropagation();
    void toggleFavoriteTrack(index, name);
  });
  return button;
}

/** The track ★ toggles in line with `currentFavoriteTracks`; hidden for an
 * upload or without the favorites database. */
function refreshTrackStars(): void {
  const shown = userdataAvailable && currentScorePath !== null;
  trackList.querySelectorAll<HTMLButtonElement>(".track-star").forEach((button) => {
    const index = parseInt(button.dataset.index ?? "-1", 10);
    const starred = currentFavoriteTracks.some((track) => track.index === index);
    const name = button.dataset.name?.trim() || `track ${index + 1}`;
    const label = starred
      ? `Unstar ${name} (a fresh open of this score shows its first starred track)`
      : `Star ${name}: a fresh open of this score shows it (stars the score too)`;
    button.hidden = !shown;
    button.textContent = starred ? "★" : "☆";
    button.title = label;
    button.setAttribute("aria-label", label);
    button.setAttribute("aria-pressed", String(starred));
  });
}

async function toggleFavoriteTrack(index: number, name: string): Promise<void> {
  const path = currentScorePath;
  if (!path) return;
  const starring = !currentFavoriteTracks.some((track) => track.index === index);
  try {
    const res = await postJson(
      starring ? "/api/favorites/tracks/add" : "/api/favorites/tracks/remove",
      { path, track: index, name },
    );
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `${starring ? "Starring" : "Unstarring"} the track failed: ${err.error}`, err.detail);
      return;
    }
    if (path !== currentScorePath) return;
    currentFavoriteTracks = withFavoriteTrack(currentFavoriteTracks, index, name, starring);
    // Starring a track stars the score.
    if (starring) favoritePaths = withFavorite(favoritePaths, path, true);
    refreshStars();
    void loadFavorites();
  } catch (e) {
    showToast("error", "Favorite tracks failed", e instanceof Error ? e.message : String(e));
  }
}

/** On a fresh open (once): only the score's first favorite track, else,
 * with Settings › "Hide percussion tracks on open", every other track. */
function showFavoriteTrackOnce(): void {
  if (!favoriteTrackPending || !api.score) return;
  favoriteTrackPending = false;
  const tracks = api.score.tracks;
  const index = favoriteTrackToShow(currentFavoriteTracks, tracks.map((track) => track.name));
  if (index !== null && showOnlyTrack(index)) {
    // The instrument shows that track, like a lick's.
    instrumentTrackChosen = false;
    followShownTracks();
    return;
  }
  const shown = tracksShownOnOpen(
    tracks.map((track) => track.isPercussion),
    loadFlag(browserStorage(), PREF_HIDE_PERCUSSION, false),
  );
  // Still listed in the sidebar, unchecked; still heard.
  if (shown) showTracks(shown);
}

async function postJson(url: string, body: unknown): Promise<Response> {
  return fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

async function toggleFavorite(path: string): Promise<void> {
  const starring = !favoritePaths.has(path);
  try {
    const res = await postJson(starring ? "/api/favorites/add" : "/api/favorites/remove", { path });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `${starring ? "Starring" : "Unstarring"} failed: ${err.error}`, err.detail);
      return;
    }
    favoritePaths = withFavorite(favoritePaths, path, starring);
    refreshStars();
    void loadFavorites();
  } catch (e) {
    showToast("error", "Favorites failed", e instanceof Error ? e.message : String(e));
  }
}

/** A row of the Favorites / Recent lists. */
/** A saved file's row; `withCover`: led by its album cover (favorites). */
function buildSavedRow(
  item: { path: string; title: string; artist: string | null; exists: boolean; cover?: string; tracks?: FavoriteTrack[] },
  withCover = false,
): HTMLDivElement {
  const row = document.createElement("div");
  row.className = "saved-row";
  row.classList.toggle("missing", !item.exists);
  if (withCover) row.append(rowCover(item.cover));
  const open = document.createElement("button");
  open.className = "saved-open";
  open.title = displayPath(item.path);
  const title = document.createElement("span");
  title.textContent = savedTitle(item);
  const sub = document.createElement("span");
  sub.className = "saved-sub";
  sub.textContent = savedSubtitle(item);
  open.append(title, sub, tagChips(tagStore, item.path));
  if (item.exists) {
    open.addEventListener("click", () => void openFilePath(item.path));
  } else {
    open.disabled = true;
    const missing = document.createElement("span");
    missing.className = "saved-missing";
    missing.textContent = "File not found";
    open.append(missing);
  }
  row.append(open);
  return row;
}

function savedAction(label: string, title: string, action: () => void): HTMLButtonElement {
  const button = document.createElement("button");
  button.className = "saved-action";
  button.textContent = label;
  button.title = title;
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    action();
  });
  return button;
}

function renderSavedEmpty(list: HTMLElement, text: string): void {
  const empty = document.createElement("div");
  empty.className = "saved-empty";
  empty.textContent = text;
  list.append(empty);
}

/** Show the candidates for a missing favorite under its row. */
async function findFavorite(favorite: FavoriteView, row: HTMLElement): Promise<void> {
  const previous = row.nextElementSibling;
  if (previous?.classList.contains("saved-candidates")) previous.remove();
  const box = document.createElement("div");
  box.className = "saved-candidates";
  box.textContent = "Looking in the library…";
  row.after(box);
  try {
    const res = await fetch(`/api/favorites/find?${new URLSearchParams({ path: favorite.path })}`);
    if (!res.ok) {
      const err = await parseApiError(res);
      box.textContent = `Find failed: ${err.error}`;
      return;
    }
    const { candidates } = await res.json() as { candidates: FindCandidate[] };
    box.textContent = "";
    if (candidates.length === 0) {
      const note = document.createElement("span");
      note.className = "saved-note";
      note.textContent = "No match in the library (Re-index after moving files)";
      box.append(note);
      return;
    }
    for (const candidate of candidates) {
      const pick = document.createElement("button");
      pick.className = "saved-candidate";
      pick.textContent = `${candidateLabel(candidate)} · ${displayPath(candidate.path)}`;
      pick.title = `Move the favorite to ${displayPath(candidate.path)}`;
      pick.addEventListener("click", () => void moveFavorite(favorite.path, candidate.path));
      box.append(pick);
    }
  } catch (e) {
    box.textContent = `Find failed: ${e instanceof Error ? e.message : String(e)}`;
  }
}

async function moveFavorite(from: string, to: string): Promise<void> {
  try {
    const res = await postJson("/api/favorites/move", { from, to });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Moving the favorite failed: ${err.error}`, err.detail);
      return;
    }
    favoritePaths = withFavorite(withFavorite(favoritePaths, from, false), to, true);
    refreshStars();
    showToast("success", "Favorite found", to);
    await loadFavorites();
  } catch (e) {
    showToast("error", "Moving the favorite failed", e instanceof Error ? e.message : String(e));
  }
}

async function removeSaved(url: string, path: string, reload: () => Promise<void>): Promise<void> {
  try {
    const res = await postJson(url, { path });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Removing failed: ${err.error}`, err.detail);
      return;
    }
    await reload();
  } catch (e) {
    showToast("error", "Removing failed", e instanceof Error ? e.message : String(e));
  }
}

/** Fetch the favorites: fills the list and the known paths; tells whether
 * the server has the favorites database at all. */
async function loadFavorites(): Promise<void> {
  try {
    const res = await fetch("/api/favorites");
    userdataAvailable = res.ok;
    if (!res.ok) {
      userdataUnavailable.hidden = false;
      favoritesSearch.hidden = true;
      searchFavoritesLabel.hidden = true;
      updateScoreStar();
      return;
    }
    // By title (the server lists them newest first).
    favorites = sortByTitle(await res.json() as FavoriteView[]);
  } catch {
    return;
  }
  searchFavoritesLabel.hidden = false;
  userdataUnavailable.hidden = true;
  favoritesSearch.hidden = false;
  favoritePaths = new Set(favorites.map((favorite) => favorite.path));
  refreshStars();
  renderFavorites();
}

/** The Favorites page's field and menus: the words left once the band
 * words and tags typed are read, the tags and the band songs wanted. */
function favoritesQuery(): { text: string; tags: TagQuery; bands: BandQuery } {
  const banded = parseBandWords(favoritesSearchInput.value, bandStore.catalog, BAND_WORDS);
  const typed = parseTagWords(banded.text, tagStore.catalog);
  return {
    text: typed.text,
    tags: tagQuery(tagStore.catalog, favoritesTags.filter, typed.words),
    bands: bandQuery(favoritesBands.filter, banded.words),
  };
}

/** `items` (favorites, licks) whose file has the tags and the band songs
 * wanted. */
function withWantedTags<Item extends { path: string }>(items: Item[], query: { tags: TagQuery; bands: BandQuery }): Item[] {
  const { tags, bands } = query;
  if (isTagQuerySet(tags)) for (const item of items) tagStore.want(item.path);
  return items.filter((item) =>
    (!isTagQuerySet(tags) || matchesTags(tagStore.of(item.path), tags)) &&
    (!isBandQuerySet(bands) || matchesBands(bandStore.songsOf(item.path), bands))
  );
}

/** The favorites the search field and the tag menu find. */
function favoritesFound(): FavoriteView[] {
  const query = favoritesQuery();
  return withWantedTags(searchSaved(favorites, query.text), query);
}

function renderFavoritesAndLicks(): void {
  renderFavorites();
  renderLicks();
}

/** The favorites matching the search field. */
function renderFavorites(): void {
  const shown = favoritesFound();
  favoritesCount.textContent = sectionCount(shown.length, favorites.length);
  favoritesList.innerHTML = "";
  if (shown.length === 0) {
    renderSavedEmpty(favoritesList, favorites.length === 0 ? "Star a score with ☆ to keep it here" : "No match");
  }
  renderGrouped(favoritesList, shown, foldedFavoriteGroups, buildFavoriteRow, (items) =>
    items.filter((favorite) => favorite.exists).map((favorite) => favorite.path)
  );
}

/** `items` in `list`: plain, or under group headers (Favorites' grouping).
 * `editablePaths`: a group's files its ✎ edits (none: no ✎). */
function renderGrouped<Item extends { path: string; artist: string | null; album?: string | null; year?: number | null }>(
  list: HTMLElement,
  items: Item[],
  folded: Set<string>,
  buildRow: (item: Item) => HTMLElement,
  editablePaths?: (items: Item[]) => string[],
): void {
  const group: GroupBy = parseGroupBy(favoritesGroup.value);
  if (group === "none") {
    for (const item of items) list.append(buildRow(item));
    return;
  }
  const namespace = groupNamespace(group);
  if (namespace !== null) for (const item of items) tagStore.want(item.path);
  const chunks = namespace === null
    ? groupItems(items, group)
    : groupByNamespace(items, tagStore.catalog, namespace, (item) => tagStore.of(item.path), untaggedLabel(group));
  for (const chunk of chunks) {
    const edit = editablePaths
      ? editButton(t("select.editGroup", { group: chunk.label }), () => editFiles(editablePaths(chunk.items)))
      : undefined;
    const section = buildGroupSection(chunk.key, chunk.label, chunk.items.length, folded, edit && groupExtras(edit));
    for (const item of chunk.items) section.body.append(buildRow(item));
    list.append(section.element);
  }
}

function buildFavoriteRow(favorite: FavoriteView): HTMLElement {
  const row = buildSavedRow(favorite, true);
  if (favorite.exists) {
    row.prepend(rowCheckbox(favoritesSelection, favorite.path));
    row.append(
      editButton(t("meta.editOne"), () => editFiles([favorite.path])),
      tagButton(tagStore, favorite.path),
      buildStarButton(favorite.path),
    );
  } else {
    const findButton = savedAction("Find", "Look for the moved file in the library", () => {
      void findFavorite(favorite, row);
    });
    const blocker = findBlocker(favorite);
    if (blocker) {
      findButton.disabled = true;
      findButton.title = blocker;
    }
    row.append(
      findButton,
      savedAction("Remove", "Remove from favorites", () => {
        favoritePaths = withFavorite(favoritePaths, favorite.path, false);
        void removeSaved("/api/favorites/remove", favorite.path, loadFavorites);
      }),
    );
  }
  return row;
}

async function loadRecents(): Promise<void> {
  let recents: RecentView[];
  try {
    const res = await fetch("/api/recents");
    if (!res.ok) return;
    recents = await res.json() as RecentView[];
  } catch {
    return;
  }
  recentsCount.textContent = sectionCount(recents.length);
  recentsClear.disabled = recents.length === 0;
  recentsList.innerHTML = "";
  if (recents.length === 0) renderSavedEmpty(recentsList, "Scores you open from Files show up here");
  recentPathsShown = recents.filter((recent) => recent.exists).map((recent) => recent.path);
  for (const recent of recents) {
    const row = buildSavedRow(recent);
    if (recent.exists) {
      row.prepend(rowCheckbox(recentsSelection, recent.path));
      row.append(
        editButton(t("meta.editOne"), () => editFiles([recent.path])),
        tagButton(tagStore, recent.path),
        buildStarButton(recent.path),
      );
    } else {
      row.append(savedAction("Remove", "Forget this file", () => {
        void removeSaved("/api/recents/remove", recent.path, loadRecents);
      }));
    }
    recentsList.append(row);
  }
}

// ── Library › Recently added ──────────────────────────────────────────────────
// The last files the index found, newest first, under their day; with the
// server's watcher (`--watch`) new files show up as they arrive, and a
// toast says so on every page.
const addedPanel = document.querySelector<HTMLElement>('#library-page .page-panel[data-panel="added"]')!;
const addedList = document.getElementById("added-list")!;
const addedCount = document.getElementById("added-count")!;
const addedNote = document.getElementById("added-note")!;
const foldedAddedGroups = new Set<string>();
const addedRequests = latestRequest();

async function loadAdded(): Promise<void> {
  const signal = addedRequests.next();
  if (!indexStatus) indexStatus = await fetchIndexStatus();
  if (indexStatus && !indexStatus.enabled) {
    addedList.replaceChildren();
    addedCount.textContent = "";
    addedNote.hidden = false;
    addedNote.textContent = t("added.unavailable");
    addedPathsShown = [];
    return;
  }
  let data: SearchResults;
  try {
    const res = await fetch(`/api/search?${recentlyAddedQuery()}`, { signal });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `${t("added.failed")}: ${err.error}`, err.detail);
      return;
    }
    data = await res.json() as SearchResults;
  } catch (e) {
    if (signal.aborted) return;
    showToast("error", t("added.failed"), e instanceof Error ? e.message : String(e));
    return;
  }
  if (signal.aborted) return;
  renderAdded(data.results);
}

function renderAdded(hits: SearchHit[]): void {
  addedCount.textContent = sectionCount(hits.length);
  addedNote.hidden = false;
  addedNote.textContent = t(indexStatus?.watching ? "added.noteWatching" : "added.note", { count: RECENTLY_ADDED_LIMIT });
  addedList.replaceChildren();
  addedPathsShown = hits.map((hit) => hit.path);
  if (hits.length === 0) {
    renderSavedEmpty(addedList, t("added.empty"));
    return;
  }
  const dayFormat = new Intl.DateTimeFormat(lang(), { weekday: "long", day: "numeric", month: "long", year: "numeric" });
  const groups = groupByDay(hits, new Date(), {
    today: t("added.today"),
    yesterday: t("added.yesterday"),
    undated: t("added.undated"),
    day: (date) => dayFormat.format(date),
  });
  for (const group of groups) {
    const section = buildGroupSection(group.key || "undated", group.label, group.items.length, foldedAddedGroups);
    for (const hit of group.items) section.body.append(buildSearchHit(hit, addedSelection));
    addedList.append(section.element);
  }
}

/** Library › Recently added, listed again. */
function showRecentlyAdded(): void {
  void switchTo(LIBRARY);
  showPanel(libraryPage, "added");
  placeSearch();
  void loadAdded();
}

/** The new-scores toast still shown, and how many it tells of. */
let newScoresToast: { count: number; handle: ToastHandle } | null = null;

function onLibraryEvent(event: LibraryEvent): void {
  // A moved file took its tags and its players along.
  void refreshTags();
  void refreshBands();
  if (!addedPanel.hidden) void loadAdded();
  if (settingsModal.classList.contains("visible")) void refreshIndexStatus();
  if (event.added === 0) return;
  // Batches close together make one toast.
  const previous = newScoresToast?.handle.shown() ? newScoresToast.count : null;
  newScoresToast?.handle.dismiss();
  const count = mergedNewCount(previous, event.added);
  const handle = showToast("info", t("added.toast", { count }), undefined, 8000, {
    label: t("added.toast.show"),
    run: showRecentlyAdded,
  });
  newScoresToast = { count, handle };
}

// Follow the watcher's news when the server watches the library.
void fetchIndexStatus().then((status) => {
  if (!status?.watching) return;
  followLibraryEvents({
    onEvent: onLibraryEvent,
    // Events may have been missed while the stream was down.
    onReconnect: () => {
      if (!addedPanel.hidden) void loadAdded();
    },
  });
});

/** Refresh the favorites, recent files and licks (when Library or Favorites is shown). */
async function refreshSavedLists(): Promise<void> {
  await loadFavorites();
  if (!userdataAvailable) return;
  await loadRecents();
  await loadLicks();
  await loadPinnedArtists();
}

recentsClear.addEventListener("click", (event) => {
  // Its own click only (it sits in the panel header).
  event.preventDefault();
  event.stopPropagation();
  void (async () => {
    try {
      const res = await fetch("/api/recents/clear", { method: "POST" });
      if (!res.ok) {
        const err = await parseApiError(res);
        showToast("error", `Clearing failed: ${err.error}`, err.detail);
        return;
      }
      await loadRecents();
    } catch (e) {
      showToast("error", "Clearing failed", e instanceof Error ? e.message : String(e));
    }
  })();
});
favoriteBtn.addEventListener("click", () => {
  if (currentScorePath) void toggleFavorite(currentScorePath);
});
// Know the favorites (and whether there are any) before Files is opened,
// for the toolbar star.
void loadFavorites();

// ── Editing files' info (Part 15) ─────────────────────────────────────────────
// The score title, ⋯ › Edit info and `e` edit the open score; ✎ edits a row,
// a group or a song's versions; "Select" checks rows for a batch. All only
// where the server lets files be edited (`html.can-edit`).
const editInfoBtn = document.getElementById("edit-info-btn") as HTMLButtonElement;
const settingsRenamePattern = document.getElementById("settings-rename-pattern") as HTMLInputElement;
const settingsRenameError = document.getElementById("settings-rename-error")!;
/** The rename pattern as the server has it ("" for the default). */
let savedRenamePattern = "";

async function loadCapabilities(): Promise<void> {
  try {
    const res = await fetch("/api/capabilities");
    if (!res.ok) return;
    const body = await res.json() as { allow_edit?: boolean };
    allowEdit = body.allow_edit === true;
  } catch {
    return;
  }
  document.documentElement.classList.toggle("can-edit", allowEdit);
  refreshEditAffordance();
  // A run of the organizer going on (the page was reloaded during it).
  if (allowEdit) void resumeOrganizer(organizerHooks);
}

/** The open score is a file on disk that may be edited. */
function canEditScore(): boolean {
  return allowEdit && currentScorePath !== null && !isReadOnlyFile(currentScorePath) && activeScoreTab(tabs) !== null;
}

/** The score title and ⋯ › Edit info, for the open score. */
function refreshEditAffordance(): void {
  const editable = allowEdit && currentScorePath !== null && !isReadOnlyFile(currentScorePath);
  scoreTitle.classList.toggle("editable", editable);
  scoreTitle.title = editable ? t("meta.titleClick") + shortcutHint("editInfo") : "";
  // Looked up here: a score can load before this part of the page has run.
  const editInfo = document.getElementById("edit-info-btn");
  if (editInfo) editInfo.hidden = !editable;
  const editMode = document.getElementById("edit-mode-btn");
  if (editMode) editMode.hidden = !editable;
  refreshOrderWrite();
  refreshLyricsSave();
  refreshChordEditsBar();
}

function editCurrentScore(): void {
  if (currentScorePath) editFiles([currentScorePath]);
}

/** Open Edit info for `paths` (at most what one save takes). */
function editFiles(paths: string[]): void {
  const { paths: shown, capped } = capFiles(paths);
  if (shown.length === 0) return;
  if (capped) showToast("info", t("select.capped", { count: shown.length }));
  closeMenus();
  void openMetadataEditor(shown, {
    toast: (kind, title, detail) => showToast(kind, title, detail),
    renamePattern,
    layoutPattern,
    saved: afterMetadataSaved,
  });
}

async function renamePattern(): Promise<string> {
  try {
    const res = await fetch("/api/settings");
    if (res.ok) {
      const body = await res.json() as { rename_pattern?: string | null };
      return body.rename_pattern || DEFAULT_RENAME_PATTERN;
    }
  } catch {
    // The default, then.
  }
  return DEFAULT_RENAME_PATTERN;
}

/** The organizer's folder layout from the settings (Edit info › Move). */
async function layoutPattern(): Promise<string> {
  try {
    const res = await fetch("/api/settings");
    if (res.ok) {
      const body = await res.json() as { layout_pattern?: string | null };
      return body.layout_pattern || DEFAULT_FOLDER_LAYOUT;
    }
  } catch {
    // The default, then.
  }
  return DEFAULT_FOLDER_LAYOUT;
}

/** Every file a search finds (`query`: its parameters), at most what one
 * save takes; a toast says when some were left out. */
async function searchPaths(query: string): Promise<string[]> {
  try {
    const res = await fetch(`/api/search/paths?${query}`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", t("select.listFailed"), `${err.error}: ${err.detail}`);
      return [];
    }
    const body = await res.json() as { paths: string[]; total: number };
    if (body.total > body.paths.length) showToast("info", t("select.capped", { count: body.paths.length }));
    return body.paths;
  } catch (e) {
    showToast("error", t("select.listFailed"), e instanceof Error ? e.message : String(e));
    return [];
  }
}

/** The shown search's query string (`extra` added), for its paths. */
function shownSearchQuery(extra: Record<string, string> = {}): string {
  const query = new URLSearchParams(searchQueryString(readSearchState(), 0, 1));
  for (const [key, value] of Object.entries(extra)) query.set(key, value);
  return query.toString();
}

/** A search group's ✎: every file of the group, not only those shown. */
async function editSearchGroup(key: string): Promise<void> {
  editFiles(await searchPaths(shownSearchQuery({ group_key: key })));
}

async function songVersionPaths(song: SongRow): Promise<string[]> {
  return searchPaths(songVersionsQueryString(readSearchState(), song.key));
}

/** A group header's extras: its 📌 (an artist) and ✎. */
function groupExtras(...extras: Array<HTMLElement | undefined>): HTMLElement {
  const box = document.createElement("span");
  box.className = "group-extras";
  for (const extra of extras) if (extra) box.append(extra);
  return box;
}

/** After a save: the open tabs, the stars, the checked files and the lists
 * follow the files (new names, new titles); the open score shows its new
 * info. */
function afterMetadataSaved(items: SaveItem[]): void {
  let reloadOpen = false;
  for (const item of items) {
    if (item.status !== "saved") continue;
    // Moved to its place: its artist's orphans moved too; emptied folders
    // are gone.
    for (const moved of item.also_moved ?? []) followMovedPath(moved.path, moved.new_path);
    currentDir = folderLeft(currentDir, item.removed_folders ?? []);
    const newPath = item.new_path ?? item.path;
    if (newPath !== item.path) {
      tagStore.rename(item.path, newPath);
      for (const selection of fileSelections) selection.rename(item.path, newPath);
      if (favoritePaths.has(item.path)) {
        favoritePaths = withFavorite(withFavorite(favoritePaths, item.path, false), newPath, true);
      }
    }
    const tab = findByPath(tabs, item.path);
    if (!tab) continue;
    const title = item.metadata?.values.title?.trim() || tab.title;
    tabs = updateTab(tabs, tab.key, { path: newPath, title });
    if (tab.sessionId !== null && tab.sessionId === currentScoreId) {
      currentScorePath = newPath;
      reloadOpen = true;
    }
  }
  persistTabs();
  renderTabs();
  refreshStars();
  if (reloadOpen) reloadOpenScore();
  refreshLibrary();
}

/** Load the open score again from its session (the server reloaded the
 * edited file into it), keeping its tracks, loop and position. */
function reloadOpenScore(): void {
  const id = currentScoreId;
  const tab = id ? findBySession(tabs, id) : undefined;
  if (!id || !tab) return;
  const snapshot = snapshotOf(tab);
  if (snapshot) tabs = updateTab(tabs, tab.key, snapshot);
  persistTabs();
  pendingRestore = findTab(tabs, tab.key) ?? null;
  favoriteTrackPending = false;
  loadScore(id);
}

/** A merged track was written into the open file (track `result.track`,
 * from `first` and `second`): it's kept right after `first` in the file's
 * view order, shown with the tracks shown, the two originals muted in this
 * tab's mixer, then the score is loaded again from its reloaded session. */
async function showMergedTrack(result: MergeSaved, first: number, second: number): Promise<void> {
  const score = api.score;
  const id = currentScoreId;
  const tab = id ? findBySession(tabs, id) : undefined;
  if (!score || !id || !tab) return;
  const names = [...score.tracks.map((track) => track.name), result.name];
  trackOrder = orderWithMerged(trackOrder ?? fileOrder(score.tracks.length), first, result.track);
  if (currentScorePath) await saveTrackOrder(currentScorePath, names);

  let mix = tab.mix;
  for (const index of [first, second]) {
    const info = score.tracks[index]?.playbackInfo;
    const file = { volume: levelFromAlphaTab(info?.volume ?? 0), pan: levelFromAlphaTab(info?.balance ?? 8) };
    mix = setTrackMix(mix, index, file, { mute: true });
  }
  const snapshot = snapshotOf(tab);
  const shown = snapshot?.tracks ?? tab.tracks;
  // Some tracks hidden: the new one joins those shown (all shown: all are).
  const tracks = shown && shown.length < score.tracks.length ? [...shown, result.track] : null;
  tabs = updateTab(tabs, tab.key, { ...snapshot, tracks, mix });
  persistTabs();

  const trackName = (index: number): string => score.tracks[index]?.name.trim() || t("setups.track", { number: index + 1 });
  const details = [t("merge.done.muted", { first: trackName(first), second: trackName(second) })];
  if (result.dropped_notes > 0) details.push(t("merge.done.dropped", { count: result.dropped_notes }));
  if (result.shared_channel) details.push(t("merge.done.shared", { track: trackName(first) }));
  if (result.backup) details.push(t("merge.done.backup"));
  details.push(...(result.warnings ?? []));
  // The two originals may go now (22.2), from the reloaded score.
  const removeOriginals = { label: t("merge.removeOriginals"), run: () => { if (!refusedWithUnsavedNotes()) removeTracksView.open([first, second]); } };
  showToast("success", t("merge.done", { name: result.name }), details.join("\n"), 12000, removeOriginals);

  pendingRestore = findTab(tabs, tab.key) ?? null;
  favoriteTrackPending = false;
  loadScore(id);
  refreshLibrary();
}

// ── Track order written into the file (22.4) ──────────────────────────────────
// The view order (13.2) offered for the file itself, in the sidebar and the
// timeline's corner: check → confirmation → save, then what the page keeps
// by track index follows the tracks (22.1) and the score is loaded again.

/** The sidebar's "Write this order into the file": while the order shown
 * isn't the file's and the file may be edited. */
function refreshOrderWrite(): void {
  const bar = document.getElementById("track-order-bar");
  if (bar) bar.hidden = trackOrder === null || !canEditScore();
}

function orderWriteButtons(): HTMLButtonElement[] {
  return ["track-order-write", "timeline-write-order"].flatMap((id) => {
    const button = document.getElementById(id);
    return button instanceof HTMLButtonElement ? [button] : [];
  });
}

/** Write the order shown into the open file. */
async function writeTrackOrder(): Promise<void> {
  const id = currentScoreId;
  const order = trackOrder;
  const buttons = orderWriteButtons();
  if (!id || !order || !canEditScore() || buttons.some((button) => button.disabled) || refusedWithUnsavedNotes()) return;
  const post = (path: string, body: object): Promise<Response> =>
    fetch(`/api/score/${id}${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  const failed = async (res: Response): Promise<void> => {
    const err = await parseApiError(res);
    const detail = res.status === 409 ? t("merge.conflict") : err.detail || err.error;
    showToast("error", t("trackOrder.failed"), detail);
  };
  for (const button of buttons) button.disabled = true;
  try {
    // A trial run first: what the save writes, other tracks that change.
    const checked = await post("/tracks/order/check", { order });
    if (!checked.ok) {
      await failed(checked);
      return;
    }
    const check = await checked.json() as EditCheck<Reordered>;
    const details = orderLines(check.order, check.names, (old) => t("setups.track", { number: old + 1 }));
    if (!await confirmFileEdit({ title: t("trackOrder.confirm.title"), details, check })) return;
    const res = await post("/tracks/order", { order, accept: acceptedOf(check) });
    if (!res.ok) {
      await failed(res);
      return;
    }
    const saved = await res.json() as Reordered & EditSavedBase;
    const notes = saved.backup ? [t("merge.done.backup")] : [];
    showToast("success", t("trackOrder.done"), [...notes, ...(saved.warnings ?? [])].join("\n"));
    reloadWithTracksMoved(id, orderRemap(saved.order));
  } catch (e) {
    showToast("error", t("trackOrder.failed"), e instanceof Error ? e.message : String(e));
  } finally {
    for (const button of buttons) button.disabled = false;
  }
}

document.getElementById("track-order-write")?.addEventListener("click", () => void writeTrackOrder());

/** What a reorder wrote: the file's track indexes in their new order, and
 * the tracks' names in it. */
interface Reordered {
  order: number[];
  names: string[];
}

/** The open file's tracks moved or were removed (`remap`, old index → new):
 * the tab's shown tracks, setups, mix and view edits and the remembered
 * lyrics choices follow (the server moved its own data and cleared the
 * view order), then the score is loaded again from its reloaded session. */
function reloadWithTracksMoved(id: string, remap: TrackRemap): void {
  const tab = findBySession(tabs, id);
  if (!tab) return;
  // Waiting chord edits name tracks by index: they go.
  pendingChordsBySession.delete(id);
  const count = api.score?.tracks.length ?? remap.length;
  const snapshot = snapshotOf(tab) ?? {};
  const merged = { ...tab, ...snapshot };
  // Every track shown is all of them, whatever the order.
  const shown = merged.tracks && merged.tracks.length < count ? merged.tracks : null;
  tabs = updateTab(tabs, tab.key, { ...snapshot, ...remapTab({ ...merged, tracks: shown }, remap) });
  persistTabs();
  if (currentFileName) remapLyricChoices(browserStorage(), currentFileName, remap);
  trackOrder = null;
  pendingRestore = findTab(tabs, tab.key) ?? null;
  favoriteTrackPending = false;
  loadScore(id);
  refreshLibrary();
}

// ── Tracks removed from the file (22.2) ───────────────────────────────────────
// A track's menu (sidebar ⋯ or right-click) › "Remove from file…": a dialog
// to tick the tracks, the server's check, the shared confirmation, the save;
// then what the page keeps by track index follows (22.1).

/** What a track's menu offers, all writing into the file (editing on, a
 * file on disk): its shown lyrics saved, its lyrics removed (formats that
 * keep lyrics), the track removed (another kept). */
function trackMenuItems(index: number): TrackMenuItem[] {
  const count = api.score?.tracks.length ?? 0;
  if (!scoreReady || !canEditScore() || index >= count) return [];
  const items: TrackMenuItem[] = [];
  if (canSaveLyrics(index)) items.push({ label: t("trackMenu.saveLyrics"), run: () => saveShownLyrics(index) });
  if (canEditLyrics()) {
    const lines = ownLyricLines(index);
    if (lines.length > 0) {
      items.push({ label: t("trackMenu.removeLyrics"), run: () => lyricsEditView.removeLyrics(index, ownLyricLines(index)) });
    }
  }
  items.push(...chordMenuItems(index));
  if (count >= 2) items.push({ label: t("trackMenu.remove"), run: () => { if (!refusedWithUnsavedNotes()) removeTracksView.open([index]); } });
  return items;
}

const trackMenu = initTrackMenu(trackList, { items: trackMenuItems });

function droppedText(part: DroppedPart): string {
  switch (part.kind) {
    case "licks":
      return t("fileEdit.removed.licks", { count: part.count });
    case "favorites":
      return t("fileEdit.dropped.favorites", { count: part.count });
    case "setups":
      return t("fileEdit.dropped.setups", { count: part.count });
    case "players":
      return t("fileEdit.dropped.players", { count: part.count });
  }
}

const removeTracksView = initRemoveTracksView({
  tracks: () => {
    const score = api.score;
    if (!score || !scoreReady) return null;
    return { names: score.tracks.map((track) => track.name), order: trackOrder ?? fileOrder(score.tracks.length) };
  },
  sessionId: () => currentScoreId,
  toast: (kind, title, detail) => showToast(kind, title, detail),
  parseError: (res) => parseApiError(res),
  saved: (result, remap, id) => {
    const details: string[] = [];
    const dropped = droppedParts(result.dropped).map(droppedText);
    if (dropped.length > 0) details.push(t("fileEdit.dropped.title", { what: dropped.join(", ") }));
    if (result.backup) details.push(t("merge.done.backup"));
    details.push(...(result.warnings ?? []));
    showToast("success", t("removeTracks.done", { count: result.tracks.length }), details.join("\n"));
    reloadWithTracksMoved(id, remap);
  },
});

/** The toast details every file edit's save shares. */
function savedDetails(result: EditSavedBase): string {
  const details: string[] = [];
  if (result.backup) details.push(t("merge.done.backup"));
  details.push(...(result.warnings ?? []));
  return details.join("\n");
}

/** The file of session `id` was written: load the score again, if open. */
function reloadEdited(id: string): void {
  if (id === currentScoreId) reloadOpenScore();
  refreshLibrary();
}

const lyricsEditView = initLyricsEditView({
  sessionId: () => currentScoreId,
  trackName: (index) => api.score?.tracks[index]?.name.trim() || t("setups.track", { number: index + 1 }),
  toast: (kind, title, detail) => showToast(kind, title, detail),
  parseError: (res) => parseApiError(res),
  download: (url) => {
    if (inDesktopApp()) {
      void saveLinkTarget(url);
      return;
    }
    const link = document.createElement("a");
    link.href = url;
    link.download = "";
    document.body.append(link);
    link.click();
    link.remove();
  },
  projected: (result, id) => {
    // The target's lyrics are its own now: no longer shown from another.
    if (currentFileName) saveLyricChoice(browserStorage(), currentFileName, result.target, null);
    showToast("success", t("lyricsEdit.projected", { name: result.target_name }), savedDetails(result));
    reloadEdited(id);
  },
  cleared: (result, id) => {
    showToast("success", t("lyricsEdit.cleared", { name: result.name }), savedDetails(result));
    reloadEdited(id);
  },
});

const chordEditView = initChordEditView({
  sessionId: () => currentScoreId,
  toast: (kind, title, detail) => showToast(kind, title, detail),
  parseError: (res) => parseApiError(res),
  saved: (result, request, id) => {
    const pending = pendingChordsBySession.get(id);
    // The hand edits are written; a cleared track's waiting ones go too.
    if (request.clear.length === 0) pending?.clear();
    for (const track of request.clear) pending?.clear(track);
    showToast("success", t("chordEdit.done"), savedDetails(result));
    reloadEdited(id);
  },
  edited: (beat: ChordBeat, edit: BeatChordEdit) => {
    const pending = pendingChords();
    const score = api.score;
    if (!pending || !score) return;
    if (edit === "revert") {
      pending.revert(beat);
    } else {
      const target = modelBeatAt(score, beat);
      pending.put({ ...beat, chord: edit }, target !== undefined && fileChordOn(score, target) !== null);
    }
    redrawChords();
  },
});

{
  const save = document.getElementById("chord-edits-save")!;
  save.title = t("chordEdit.saveTitle");
  save.addEventListener("click", () => {
    const pending = pendingChords();
    if (!pending || pending.count === 0 || !canEditChords() || chordEditView.isBusy()) return;
    chordEditView.save({ clear: [], changes: pending.changes() }, t("chordEdit.confirm.hand", { count: pending.count }));
  });
  document.getElementById("chord-edits-discard")!.addEventListener("click", () => {
    const pending = pendingChords();
    if (!pending || pending.count === 0) return;
    const count = pending.count;
    pending.clear();
    redrawChords();
    showToast("info", t("chordEdit.discarded", { count }));
  });
}

// Each list's "Select" toggle and bar.
{
  const search = attachSelection(searchSelection, searchResults, {
    selectAll: () => searchPaths(shownSearchQuery()),
    edit: editFiles,
    tag: tagFiles,
    band: setBandStatus,
  });
  searchSongs.after(search.toggle);
  // In the search's own box: it moves with it (Library, artist view).
  librarySearch.append(search.bar);

  const favoritesBatch = attachSelection(favoritesSelection, favoritesList, {
    selectAll: () => favoritesFound()
      .filter((favorite) => favorite.exists)
      .map((favorite) => favorite.path),
    edit: editFiles,
    tag: tagFiles,
    band: setBandStatus,
  });
  favoritesSearch.append(favoritesBatch.toggle);
  favoritesList.before(favoritesBatch.bar);

  const recentBatch = attachSelection(recentsSelection, recentsList, {
    selectAll: () => recentPathsShown,
    edit: editFiles,
    tag: tagFiles,
    band: setBandStatus,
  });
  recentsClear.before(recentBatch.toggle);
  recentsList.before(recentBatch.bar);

  const addedBatch = attachSelection(addedSelection, addedList, {
    selectAll: () => addedPathsShown,
    edit: editFiles,
    tag: tagFiles,
    band: setBandStatus,
  });
  document.getElementById("added-header")!.append(addedBatch.toggle);
  addedList.before(addedBatch.bar);

  const browseBatch = attachSelection(browseSelection, fileList, {
    selectAll: () => browseFilesShown,
    edit: editFiles,
    tag: tagFiles,
    band: setBandStatus,
  });
  breadcrumbs.after(browseBatch.toggle);
  fileList.before(browseBatch.bar);
}

editInfoBtn.addEventListener("click", editCurrentScore);

// ── Tags (Part 14) ───────────────────────────────────────────────────────────
// The user's words on files, from the score bar's 🏷, the rows' and a
// selection's "Tags…"; a filter and groupings of Search and Favorites; the
// tags themselves in Favorites › Tags.
const scoreTagsBtn = document.getElementById("score-tags-btn") as HTMLButtonElement;
const tagsPanel = document.querySelector<HTMLElement>('#favorites-page .page-panel[data-panel="tags"]')!;
const tagsPage = initTagsPage(tagStore, { list: listTaggedFiles });

/** Tag the checked files (at most what one request takes). */
function tagFiles(paths: string[], anchor: HTMLElement): void {
  const { paths: some, capped } = capFiles(paths);
  if (capped) showToast("info", t("select.capped", { count: some.length }));
  void openTagEditor(tagStore, anchor, some);
}

/** The score bar's 🏷, for the open score. */
function updateScoreTags(): void {
  scoreTagsBtn.hidden = !tagStore.available || !scoreReady;
  if (scoreTagsBtn.hidden) return;
  const path = currentScorePath;
  scoreTagsBtn.disabled = path === null;
  if (path !== null) tagStore.want(path);
  const tags = path === null ? [] : tagsOf(tagStore.catalog, tagStore.of(path));
  scoreTagsBtn.textContent = tags.length > 0 ? `🏷 ${tags.length}` : "🏷";
  const names = tags.map((tag) => tagLabel(tagStore.catalog, tag)).join(", ");
  scoreTagsBtn.title = path === null ? t("tags.score.upload") : names ? t("tags.score", { tags: names }) : t("tags.edit");
  scoreTagsBtn.setAttribute("aria-label", scoreTagsBtn.title);
}
scoreTagsBtn.addEventListener("click", () => {
  if (currentScorePath !== null) void openTagEditor(tagStore, scoreTagsBtn, [currentScorePath]);
});

/** What the files without a tag of the namespace grouped by are under. */
function untaggedLabel(group: GroupBy): string {
  const space = tagStore.catalog.namespaces.find((other) => other.id === groupNamespace(group));
  return t("group.tag.none", { name: space?.name ?? "" });
}

/** List the files with `tag` in Library › Search, the other filters
 * cleared (but the user's instrument). */
function listTaggedFiles(tag: Tag): void {
  if (indexStatus !== null && !indexStatus.enabled) {
    showToast("info", t("tags.noSearch"));
    return;
  }
  void switchTo(LIBRARY);
  showPanel(libraryPage, "search");
  placeSearch(false, false);
  applyControls({
    ...emptyControls(parseGroupBy(searchGroup.value)),
    sort: parseSearchSort(searchSort.value),
    tags: { include: [tag.id], exclude: [] },
  });
  onSearchChange(true);
}

/** The remembered grouping was put back (it waits for the namespaces). */
let tagGroupsKnown = false;

/** A "Group: ambiance" per namespace in both grouping menus; a namespace
 * that's gone leaves no grouping. */
function fillTagGroups(): void {
  if (!tagStore.available) return;
  const menus = [[searchGroup, PREF_SEARCH_GROUP], [favoritesGroup, PREF_FAVORITES_GROUP]] as const;
  let regrouped = false;
  for (const [select, pref] of menus) {
    const remembered = tagGroupsKnown ? "none" : parseGroupBy(readPref(pref));
    const before = select.value;
    for (const option of [...select.options]) if (groupNamespace(parseGroupBy(option.value)) !== null) option.remove();
    for (const space of tagStore.catalog.namespaces) {
      select.append(new Option(t("group.tag", { name: space.name }), `tag:${space.id}`));
    }
    select.value = before;
    if (groupNamespace(remembered) !== null) {
      // The artist view open again on reload: the library's, for later.
      if (select === searchGroup && searchOwner !== "library") {
        savedControls.library = { ...savedControls.library, group: remembered };
      } else {
        select.value = remembered;
        regrouped = true;
      }
    }
    if (select.selectedIndex < 0) {
      select.value = "none";
      regrouped = true;
    }
  }
  tagGroupsKnown = true;
  if (!regrouped) return;
  renderFavoritesAndLicks();
  if (isSearchActive(readSearchState())) void runSearch(0);
}

/** The band menus with the bands and songs now; the Favorites lists
 * depend on the songs. (Search results don't run again, as for tags.) */
function bandFiltersChanged(): void {
  searchBands.refresh();
  favoritesBands.refresh();
  if (isBandQuerySet(favoritesQuery().bands)) renderFavoritesAndLicks();
}

/** The Favorites lists depend on the files' tags. */
function favoritesUseTags(): boolean {
  return isTagQuerySet(favoritesQuery().tags) || groupNamespace(parseGroupBy(favoritesGroup.value)) !== null;
}

tagStore.onChange(() => {
  document.documentElement.classList.toggle("can-tag", tagStore.available);
  searchTags.refresh();
  favoritesTags.refresh();
  fillTagGroups();
  if (favoritesUseTags()) renderFavoritesAndLicks();
  refreshChips(tagStore);
  refreshTagEditor();
  updateScoreTags();
  tagsPage.render();
  bandsPage.render();
});

/** The tags, and those of the files shown, again. */
async function refreshTags(): Promise<void> {
  await tagStore.refresh();
  if (!tagsPanel.hidden) await tagsPage.loadMissing();
}

// ── Organize (16.2): a folder's scores into the folder layout ───────────────

const organizerHooks: OrganizerHooks = {
  toast: (kind, title, detail) => showToast(kind, title, detail),
  editInfo: (paths, saved) => {
    void openMetadataEditor(paths, {
      toast: (kind, title, detail) => showToast(kind, title, detail),
      renamePattern,
      layoutPattern,
      saved: (items) => {
        afterMetadataSaved(items);
        saved();
      },
    });
  },
  moved: afterFilesMoved,
};

/** Open the organizer on `folder` (the library when `null`). */
function organize(folder: string | null): void {
  closeMenus();
  openOrganizer(folder, organizerHooks);
}

/** A score moved (its content as it was): the checked files, the stars and
 * its tab follow it (the server moved its session: nothing reloads). The
 * caller persists and renders. */
function followMovedPath(oldPath: string, newPath: string): void {
  tagStore.rename(oldPath, newPath);
  for (const selection of fileSelections) selection.rename(oldPath, newPath);
  if (favoritePaths.has(oldPath)) {
    favoritePaths = withFavorite(withFavorite(favoritePaths, oldPath, false), newPath, true);
  }
  const tab = findByPath(tabs, oldPath);
  if (!tab) return;
  tabs = updateTab(tabs, tab.key, { path: newPath });
  if (tab.sessionId !== null && tab.sessionId === currentScoreId) currentScorePath = newPath;
}

/** After an organizer run (16.3): the open tabs, the stars and the checked
 * files follow the moved files (the server moved its sessions too: nothing
 * reloads); Browse leaves a folder the run removed; the lists refresh. */
function afterFilesMoved(result: ApplyResult): void {
  for (const [oldPath, newPath] of movedPaths(result)) followMovedPath(oldPath, newPath);
  currentDir = folderLeft(currentDir, result.removed_folders);
  persistTabs();
  renderTabs();
  refreshStars();
  refreshLibrary();
}

/** A folder row's 🗂 (only where files can be edited). */
function organizeButton(folder: string): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "organize-btn edit-only";
  button.textContent = "🗂";
  button.title = t("organize.folder.title");
  button.setAttribute("aria-label", t("organize.folder.title"));
  button.addEventListener("click", (event) => {
    event.stopPropagation();
    organize(folder);
  });
  return button;
}

{
  const here = document.createElement("button");
  here.type = "button";
  here.className = "organize-here edit-only";
  here.textContent = `🗂 ${t("organize.open")}`;
  here.title = t("organize.open.title");
  here.addEventListener("click", () => organize(currentDir || null));
  breadcrumbs.after(here);
  document.getElementById("organize-nav")?.addEventListener("click", () => organize(null));
}

/** Settings › File names when renaming: the server's pattern. */
async function loadRenamePattern(): Promise<void> {
  settingsRenameError.hidden = true;
  if (!allowEdit) return;
  try {
    const res = await fetch("/api/settings");
    if (!res.ok) return;
    const body = await res.json() as { rename_pattern?: string | null };
    savedRenamePattern = body.rename_pattern ?? "";
    settingsRenamePattern.value = savedRenamePattern;
  } catch {
    // Left as it was.
  }
}

/** Keep the rename pattern when it changed; whether Settings may close
 * (a pattern the server refuses keeps it open, saying why). */
async function saveRenamePattern(): Promise<boolean> {
  settingsRenameError.hidden = true;
  const typed = settingsRenamePattern.value.trim();
  if (!allowEdit || typed === savedRenamePattern) return true;
  try {
    const res = await postJson("/api/settings", { rename_pattern: typed === "" ? null : typed });
    if (!res.ok) {
      const err = await parseApiError(res);
      settingsRenameError.textContent = err.detail || err.error;
      settingsRenameError.hidden = false;
      return false;
    }
    savedRenamePattern = typed;
    return true;
  } catch (e) {
    settingsRenameError.textContent = e instanceof Error ? e.message : String(e);
    settingsRenameError.hidden = false;
    return false;
  }
}

void loadCapabilities();

// ── Pinned artists (Favorites › Artists) ──────────────────────────────────────
// Pinned from the list's own box, the search results (rows, artist group
// headers) or the open score's MusicBrainz panel. Opening one moves the
// library search (box, filters, results) into the artist view, scoped to
// them; the view keeps its own text and filters apart from Library › Search
// (the instrument filters and tunings are shared: they're the user's).
const artistsPanel = document.querySelector<HTMLElement>('#favorites-page .page-panel[data-panel="artists"]')!;
const artistsCount = document.getElementById("artists-count")!;
const artistsListView = document.getElementById("artists-list-view")!;
const artistsList = document.getElementById("artists-list")!;
const artistsAddInput = document.getElementById("artists-add-input") as HTMLInputElement;
const artistView = document.getElementById("artist-view")!;
const artistViewName = document.getElementById("artist-view-name")!;
const artistViewFiles = document.getElementById("artist-view-files")!;
const artistViewPin = document.getElementById("artist-view-pin") as HTMLButtonElement;
const artistSearchSlot = document.getElementById("artist-search-slot")!;
const searchUnavailableNote = document.getElementById("search-unavailable")!;
const searchArtistField = searchArtist.closest<HTMLElement>(".suggest")!;

let pinnedArtists: PinnedArtist[] = [];
/** The pinned keys known to the page, for every 📌 toggle. */
let pinnedKeys = new Set<string>();
/** The artist whose view shows (unpinned from its header, it stays open
 * until the user goes back). */
let openArtist: PinnedArtist | null = null;
/** The artist open before a reload, reopened once the pins are known. */
let artistToReopen: string | null = readPref(PREF_OPEN_ARTIST) || null;
/** Where the library search is: Library › Search, or the artist view. */
let searchOwner: "library" | "artist" = "library";
/** What each place's search controls hold while the other one has them. */
const savedControls: Record<"library" | "artist", SearchControls> = {
  library: emptyControls("none"),
  artist: emptyControls("album"),
};

async function loadPinnedArtists(): Promise<void> {
  try {
    const res = await fetch("/api/artists");
    // Unavailable: the Favorites page already says the database is.
    if (!res.ok) return;
    pinnedArtists = await res.json() as PinnedArtist[];
  } catch {
    return;
  }
  pinnedKeys = new Set(pinnedArtists.map((artist) => artist.key));
  if (artistToReopen) {
    openArtist = findPinned(pinnedArtists, artistToReopen);
    artistToReopen = null;
    placeSearch();
  } else if (openArtist) {
    // Fresher counts; an artist unpinned meanwhile stays open as it was.
    openArtist = findPinned(pinnedArtists, openArtist.key) ?? openArtist;
  }
  renderArtists();
  showArtistView();
  refreshPins();
}

function renderArtists(): void {
  const shown = filterArtists(pinnedArtists, artistsAddInput.value);
  artistsCount.textContent = sectionCount(shown.length, pinnedArtists.length);
  artistsList.innerHTML = "";
  if (pinnedArtists.length === 0) {
    renderSavedEmpty(artistsList, "No pinned artist yet: pick one above, or use 📌 in search results or in a score's MusicBrainz panel.");
    return;
  }
  if (shown.length === 0) {
    renderSavedEmpty(artistsList, "No pinned artist matches: pick a library artist from the list to pin one.");
    return;
  }
  for (const artist of shown) artistsList.append(buildArtistRow(artist));
}

function buildArtistRow(artist: PinnedArtist): HTMLElement {
  const row = document.createElement("div");
  row.className = "saved-row artist-row";
  const open = document.createElement("button");
  open.className = "saved-open";
  open.title = `${artist.name}: their files in the library`;
  const name = document.createElement("span");
  name.textContent = artist.name;
  const sub = document.createElement("span");
  sub.className = "saved-sub";
  sub.textContent = [artistFilesLabel(artist.files), artist.mbid ? "MusicBrainz" : ""].filter(Boolean).join(" · ");
  open.append(name, sub);
  open.addEventListener("click", () => openArtistView(artist));
  row.append(open, buildPinButton(artist));
  return row;
}

function applyPinLook(button: HTMLButtonElement): void {
  const look = pinLook(button.dataset.artistName ?? "", pinnedKeys.has(button.dataset.artistKey ?? ""));
  button.title = look.label;
  button.setAttribute("aria-label", look.label);
  button.setAttribute("aria-pressed", String(look.pressed));
}

/** A 📌 toggle for `artist`; every toggle of an artist is kept in step. */
function buildPinButton(artist: ArtistRef): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "pin-btn";
  button.textContent = "📌";
  setPinTarget(button, artist);
  button.addEventListener("click", (event) => {
    event.preventDefault();
    event.stopPropagation();
    void togglePin(artist);
  });
  return button;
}

function setPinTarget(button: HTMLButtonElement, artist: ArtistRef): void {
  button.dataset.artistKey = artist.key;
  button.dataset.artistName = artist.name;
  applyPinLook(button);
}

function refreshPins(): void {
  document.querySelectorAll<HTMLButtonElement>(".pin-btn[data-artist-key]").forEach(applyPinLook);
}

async function pinArtist(name: string, mbid: string | null): Promise<PinnedArtist | null> {
  try {
    const res = await postJson("/api/artists/pin", { name, mbid });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Pinning failed: ${err.error}`, err.detail);
      return null;
    }
    return await res.json() as PinnedArtist;
  } catch (e) {
    showToast("error", "Pinning failed", e instanceof Error ? e.message : String(e));
    return null;
  }
}

async function togglePin(artist: ArtistRef): Promise<void> {
  if (!pinnedKeys.has(artist.key)) {
    const stored = await pinArtist(artist.name, artist.mbid);
    if (!stored) return;
    pinnedKeys = withPinned(withPinned(pinnedKeys, artist.key, true), stored.key, true);
    showToast("success", `Pinned ${stored.name}`, "Favorites › Artists", 2500);
  } else {
    try {
      const res = await postJson("/api/artists/unpin", { key: artist.key });
      if (!res.ok) {
        const err = await parseApiError(res);
        showToast("error", `Unpinning failed: ${err.error}`, err.detail);
        return;
      }
    } catch (e) {
      showToast("error", "Unpinning failed", e instanceof Error ? e.message : String(e));
      return;
    }
    pinnedKeys = withPinned(pinnedKeys, artist.key, false);
  }
  refreshPins();
  await loadPinnedArtists();
}

const artistsAdd = attachSuggest({
  input: artistsAddInput,
  list: document.getElementById("artists-add-list") as HTMLUListElement,
  load: (text, signal) => loadSuggestions("artist", text, signal),
  onChange: (immediate) => {
    // Typing filters the pinned artists; a picked suggestion is pinned;
    // Enter opens the only artist left.
    if (!immediate) {
      renderArtists();
      return;
    }
    if (artistsAdd.isPicked()) {
      void (async () => {
        const stored = await pinArtist(artistsAddInput.value, null);
        if (!stored) return;
        artistsAdd.set("", false);
        await loadPinnedArtists();
        showToast("success", `Pinned ${stored.name}`, undefined, 2500);
      })();
      return;
    }
    const shown = filterArtists(pinnedArtists, artistsAddInput.value);
    if (shown.length === 1 && artistsAddInput.value.trim() !== "") openArtistView(shown[0]);
  },
});

function openArtistView(artist: PinnedArtist): void {
  openArtist = artist;
  writePref(PREF_OPEN_ARTIST, artist.key);
  // Another artist: a fresh search (grouped by album).
  savedControls.artist = emptyControls("album");
  showArtistView();
  placeSearch(true);
}

function closeArtistView(): void {
  openArtist = null;
  writePref(PREF_OPEN_ARTIST, "");
  showArtistView();
  placeSearch();
  renderArtists();
  artistsAddInput.focus();
}

function showArtistView(): void {
  artistView.hidden = openArtist === null;
  artistsListView.hidden = openArtist !== null;
  if (!openArtist) return;
  artistViewName.textContent = openArtist.name;
  artistViewFiles.textContent = artistFilesLabel(openArtist.files);
  setPinTarget(artistViewPin, openArtist);
}

/** Where the library search belongs now: the artist view while it shows,
 * else Library › Search. */
function wantedSearchOwner(): "library" | "artist" {
  return tabs.active.kind === "favorites" && !artistsPanel.hidden && openArtist !== null ? "artist" : "library";
}

/** Move the library search where it belongs, each place getting back its
 * own text and filters; `fresh`: put the artist view's back even when it's
 * there already (another artist). `run`: search again (not when the page
 * switch refreshes the search itself). */
function placeSearch(fresh = false, run = true): void {
  const owner = wantedSearchOwner();
  if (owner === searchOwner && !fresh) return;
  if (owner !== searchOwner) savedControls[searchOwner] = captureControls();
  // Another place's search: the files checked in the last one go.
  if (owner !== searchOwner) searchSelection.setActive(false);
  searchOwner = owner;
  if (owner === "artist") {
    artistSearchSlot.append(librarySearch, searchResults);
  } else {
    searchUnavailableNote.before(librarySearch);
    searchUnavailableNote.after(searchResults);
  }
  searchArtistField.hidden = owner === "artist";
  applyControls(savedControls[owner]);
  // Another place's search: from the top, its groups open.
  shownSearch = "";
  if (!run) return;
  if (isSearchActive(readSearchState())) void runSearch(0);
  else showDirectoryListing();
}

function captureControls(): SearchControls {
  const tempo = currentTempo();
  return {
    q: searchInput.value,
    artist: searchArtist.value,
    artist_picked: artistSuggest.isPicked(),
    album: searchAlbum.value,
    album_picked: albumSuggest.isPicked(),
    family: searchFamily.value,
    lyrics: searchLyrics.value,
    genre: searchGenre.value,
    genre_picked: genreSuggest.isPicked(),
    artist_type: searchArtistType.value,
    country: searchCountry.value,
    favorite: searchFavorites.checked,
    tags: searchTags.filter,
    bands: searchBands.filter,
    notes: searchNotes.value,
    any_key: searchAnyKey.checked,
    run: searchRun.checked,
    min_run: clampMinRun(searchMinRun.valueAsNumber),
    min_bars: clampMinBars(searchMinBars.valueAsNumber),
    passage: searchPassage,
    tempo_min: tempo.tempo_min,
    tempo_max: tempo.tempo_max,
    group: parseGroupBy(searchGroup.value),
    sort: parseSearchSort(searchSort.value),
  };
}

function applyControls(controls: SearchControls): void {
  searchInput.value = controls.q;
  artistSuggest.set(controls.artist, controls.artist_picked);
  albumSuggest.set(controls.album, controls.album_picked);
  genreSuggest.set(controls.genre, controls.genre_picked);
  // A value a select no longer offers falls back to its placeholder.
  searchFamily.value = controls.family;
  searchLyrics.value = controls.lyrics;
  searchArtistType.value = controls.artist_type;
  searchCountry.value = controls.country;
  searchFavorites.checked = controls.favorite;
  searchTags.filter = controls.tags;
  searchBands.filter = controls.bands;
  searchNotes.value = controls.notes;
  searchAnyKey.checked = controls.any_key;
  searchRun.checked = controls.run;
  searchMinRun.value = String(controls.min_run);
  searchMinBars.value = String(clampMinBars(controls.min_bars));
  showSearchPassage(controls.passage);
  searchGroup.value = controls.group;
  // Its namespace is gone since.
  if (searchGroup.selectedIndex < 0) searchGroup.value = "none";
  searchSort.value = controls.sort;
  if (isVersionSort(controls.sort)) showSongsToggle(true);
  if (tempoRange) {
    searchTempoMin.value = String(controls.tempo_min ?? tempoRange.min);
    searchTempoMax.value = String(controls.tempo_max ?? tempoRange.max);
    showTempo();
  }
  markActiveFilters();
}

document.getElementById("artist-back")!.addEventListener("click", closeArtistView);
artistViewPin.addEventListener("click", () => {
  if (openArtist) void togglePin(openArtist);
});

// ── Licks & riffs ─────────────────────────────────────────────────────────────
// Bars of one track saved from the loop selection ("★ Save…"), listed in the
// Files dialog; opening one shows only its track with those bars looped.
const lickDialog     = document.getElementById("lick-dialog") as HTMLFormElement;
const lickPlace      = document.getElementById("lick-place")!;
const lickNameInput  = document.getElementById("lick-name") as HTMLInputElement;
const lickCancel     = document.getElementById("lick-cancel") as HTMLButtonElement;
const licksList      = document.getElementById("licks-list")!;
const licksCountEl   = document.getElementById("licks-count")!;
const licksFilterButtons = Array.from(
  document.querySelectorAll<HTMLButtonElement>(".licks-filter button[data-filter]"),
);

let lickFilter: LickFilter = "all";
let licks: LickView[] = [];
/** Saved from Files while its score loads: shown once it's in. */
/** Bars of a file to show looped: a lick, or a search match (20.5). */
type BarsToShow = Pick<LickView, "path" | "track" | "first_bar" | "last_bar">;
let pendingLick: BarsToShow | null = null;
/** Its track is being rendered alone; the loop follows once rendered. */
let lickToLoop: BarsToShow | null = null;

interface LickSelection {
  path: string;
  track: number;
  trackName: string;
  bars: BarRange;
}

/** Whether `track` is played on keys (see `isKeyboardTrack`). */
function isPianoTrack(track: alphaTab.model.Track): boolean {
  const pitched = track.staves.filter((staff) => !staff.isPercussion);
  return pitched.length > 0
    && isKeyboardTrack(pitched.length, pitched.some((staff) => staff.showTablature), track.playbackInfo.program);
}

/** What the selection menu's items depend on (Part 20.0). The track: the
 * one right-clicked or pressed last, else the only one shown. */
function selectionState(): SelectionState {
  const rendered = api.tracks.map((track) => track.index);
  const track = rangeTrack ?? (rendered.length === 1 ? rendered[0] : null);
  const scoreTrack = track === null ? undefined : api.score?.tracks[track];
  const pitched = scoreTrack?.staves.filter((staff) => !staff.isPercussion) ?? [];
  return {
    userdata: userdataAvailable,
    scoreReady,
    path: currentScorePath,
    bars: loopBars,
    track: track !== null && scoreTrack ? track : null,
    tabTrack: tabStaffOf(track) !== null,
    pitchedTrack: pitched.length > 0,
    pianoTrack: scoreTrack !== undefined && isPianoTrack(scoreTrack),
    bassDone: track !== null && loopBars ? modesDone(bassRemovals, track, loopBars.firstBar, loopBars.lastBar) : [],
    playable: scoreReady && (soundFontReady || scoreHasBackingTrack),
    index: indexStatus?.enabled === true,
  };
}

/** What "★ Save as lick or riff…" would save: a score opened from disk, a
 * loop range of whole bars and the selection's track. */
function lickSelection(): LickSelection | null {
  const state = selectionState();
  if (saveLickBlock(state) !== null || state.path === null || state.bars === null || state.track === null) return null;
  const scoreTrack = api.score?.tracks[state.track];
  if (!scoreTrack) return null;
  return { path: state.path, track: state.track, trackName: scoreTrack.name, bars: state.bars };
}

/** "Lead · bars 5–8", or "Bars 5–8" while the track isn't known. */
function selectionHeading(state: SelectionState): string {
  if (state.bars === null) return loopRangeLabel.textContent ?? "";
  const scoreTrack = state.track === null ? undefined : api.score?.tracks[state.track];
  return scoreTrack && state.track !== null
    ? defaultLickName(scoreTrack.name, state.track, state.bars.firstBar, state.bars.lastBar)
    : formatBarRange(state.bars);
}

/** Where the open menu goes: at the right-click, else above its ⋯. */
let selectionMenuPointer: { x: number; y: number } | null = null;

function placeSelectionMenu(): void {
  const width = selectionMenuPanel.offsetWidth;
  const height = selectionMenuPanel.offsetHeight;
  const place = selectionMenuPointer
    ? placeAtPointer(selectionMenuPointer.x, selectionMenuPointer.y, width, height, window.innerWidth, window.innerHeight)
    : (() => {
      const anchor = selectionMenu.querySelector("summary")!.getBoundingClientRect();
      return placeAbove(anchor.left, anchor.top, width, height, window.innerWidth);
    })();
  selectionMenuPanel.style.left = `${place.left}px`;
  selectionMenuPanel.style.top = `${place.top}px`;
}

/** The beat a right-click opened the selection menu on (its Chord… item). */
let selectionChordBeat: alphaTab.model.Beat | null = null;

/** The selection menu's items, and "Chord… (this beat)" when it was opened
 * by a right-click on a beat (22.6c). */
function withChordBeat(actions: SelectionAction[]): SelectionAction[] {
  const beat = selectionChordBeat;
  if (!beat) return actions;
  return [...actions, { id: "chordBeat", label: "selection.chordBeat", blocked: canEditChordAt(beat) ? null : "selection.blocked.chordBeat" }];
}

function pickSelectionAction(id: SelectionActionId): void {
  switch (id) {
    case "chordBeat":
      if (selectionChordBeat) openChordEditor(selectionChordBeat);
      break;
    case "saveLick":
      openLickDialog();
      break;
    case "exportImage":
      openImageDialog();
      break;
    case "copyTab":
      copySelectionTab();
      break;
    case "positions":
      void openPositionsDialog();
      break;
    case "findPassage":
      void findPassage();
      break;
    case "findBars":
      void findBars();
      break;
    case "practice":
      openPracticeDialog();
      break;
    default:
      if (id.startsWith("bass:")) removeBass(id.slice("bass:".length) as BassMode);
  }
}

/** Redraw the selection menu's items for the current state (called when
 * the loop range, the score or the user data change). */
function updateLickSave(): void {
  const state = selectionState();
  renderSelectionMenu(selectionMenuPanel, selectionHeading(state), withChordBeat(selectionActions(state)), pickSelectionAction);
  if (selectionMenu.open) placeSelectionMenu();
}

selectionMenu.addEventListener("toggle", () => {
  if (selectionMenu.open) {
    updateLickSave();
    return;
  }
  selectionMenuPointer = null;
  selectionChordBeat = null;
  selectionMenuPanel.style.left = "";
  selectionMenuPanel.style.top = "";
});

/** Open the menu at a right-click on (`x`, `y`). */
function openSelectionMenuAt(x: number, y: number): void {
  closeMenus(selectionMenu);
  selectionMenuPointer = { x, y };
  selectionMenu.open = true;
  updateLickSave();
}

// A right-click inside the selected bars opens the menu there, for the
// track clicked (with "Chord… (this beat)"); on another beat a chord may
// go on, the beat's own menu (22.6c); anywhere else the browser's menu.
scoreContainer.addEventListener("contextmenu", (event) => {
  if (!scoreReady) return;
  const box = atContainer.getBoundingClientRect();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const lookup = (api as any).renderer?.boundsLookup;
  const beat = lookup?.getBeatAtPos(event.clientX - box.left, event.clientY - box.top) as alphaTab.model.Beat | null | undefined;
  if (!beat) return;
  const selecting = !loopRange.hidden && loopSelection.phase === "idle" && loopBars !== null;
  if (selecting && barInSelection(loopBars, beat.voice.bar.masterBar.index)) {
    event.preventDefault();
    rangeTrack = beat.voice.bar.staff.track.index;
    selectionChordBeat = beat;
    openSelectionMenuAt(event.clientX, event.clientY);
    return;
  }
  if (!canEditChordAt(beat)) return;
  event.preventDefault();
  trackMenu.openItems([{ label: t("beatMenu.chord"), run: () => openChordEditor(beat) }], event.clientX, event.clientY);
});

function openLickDialog(): void {
  const selection = lickSelection();
  if (!selection) return;
  const where = defaultLickName(selection.trackName, selection.track, selection.bars.firstBar, selection.bars.lastBar);
  lickPlace.textContent = `${where} as`;
  lickNameInput.value = "";
  lickNameInput.placeholder = `Name (optional) — ${where}`;
  lickDialog.classList.add("visible");
  lickNameInput.focus();
}

function closeLickDialog(): void {
  lickDialog.classList.remove("visible");
}

function checkedLickKind(): LickKind {
  const checked = lickDialog.querySelector<HTMLInputElement>('input[name="lick-kind"]:checked');
  return checked?.value === "riff" ? "riff" : "lick";
}

async function saveLick(): Promise<void> {
  const selection = lickSelection();
  if (!selection) {
    closeLickDialog();
    return;
  }
  const kind = checkedLickKind();
  try {
    const res = await postJson(
      "/api/licks/add",
      newLick(selection.path, selection.track, selection.bars, kind, lickNameInput.value),
    );
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Saving failed: ${err.error}`, err.detail);
      return;
    }
    const saved = await res.json() as LickView;
    closeLickDialog();
    showToast("success", `${kindLabel(kind)} saved`, lickTitle(saved));
    void loadLicks();
  } catch (e) {
    showToast("error", "Saving failed", e instanceof Error ? e.message : String(e));
  }
}

lickDialog.addEventListener("submit", (event) => {
  event.preventDefault();
  void saveLick();
});
lickCancel.addEventListener("click", closeLickDialog);
// The global shortcuts skip inputs, so Escape in the name field is handled here.
lickDialog.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.stopPropagation();
    closeLickDialog();
  }
});
lickDialog.addEventListener("mousedown", (event) => event.stopPropagation());

// ── Export the selected bars as an image (Part 20.1) ─────────────────────────
// Selection menu › Export image…: a second alphaTab draws only those bars of
// the shown tracks out of sight (src/imageRender.ts), as SVG with the music
// font inside, or as PNG; downloaded or copied. Options remembered.
const imageDialog       = document.getElementById("image-dialog")!;
const imagePlace        = document.getElementById("image-place")!;
const imageScaleRow     = document.getElementById("image-scale-row")!;
const imageTransparent  = document.getElementById("image-transparent") as HTMLInputElement;
const imageTitleBox     = document.getElementById("image-title") as HTMLInputElement;
const imageStatus       = document.getElementById("image-status")!;
const imageDownloadBtn  = document.getElementById("image-download-btn") as HTMLButtonElement;
const imageCopyBtn      = document.getElementById("image-copy-btn") as HTMLButtonElement;
const imageCloseBtn     = document.getElementById("image-close-btn") as HTMLButtonElement;

/** The bars the open dialog exports, kept as they were when it opened. */
let imageBars: BarRange | null = null;
let imageBusy = false;

function checkedImageValue(name: string): string | null {
  return imageDialog.querySelector<HTMLInputElement>(`input[name="${name}"]:checked`)?.value ?? null;
}

function checkImageValue(name: string, value: string): void {
  for (const input of imageDialog.querySelectorAll<HTMLInputElement>(`input[name="${name}"]`)) input.checked = input.value === value;
}

function imageOptionsFromDialog(): ImageOptions {
  return parseImageOptions(JSON.stringify({
    format: checkedImageValue("image-format"),
    scale: Number(checkedImageValue("image-scale")),
    colors: checkedImageValue("image-colors"),
    transparent: imageTransparent.checked,
    title: imageTitleBox.checked,
  }));
}

function showImageOptions(options: ImageOptions): void {
  checkImageValue("image-format", options.format);
  checkImageValue("image-scale", String(options.scale));
  checkImageValue("image-colors", options.colors);
  imageTransparent.checked = options.transparent;
  imageTitleBox.checked = options.title;
  refreshImageDialog();
}

function refreshImageDialog(): void {
  const options = imageOptionsFromDialog();
  for (const input of imageScaleRow.querySelectorAll("input")) input.disabled = options.format !== "png";
  const copyable = canCopyImage();
  imageCopyBtn.disabled = imageBusy || !copyable;
  imageCopyBtn.title = copyable ? t("image.copy.title") : t("image.copy.unavailable");
  imageDownloadBtn.disabled = imageBusy;
}

function openImageDialog(): void {
  const state = selectionState();
  if (exportImageBlock(state) !== null || state.bars === null) return;
  imageBars = state.bars;
  imagePlace.textContent = formatBarRange(state.bars);
  imageStatus.textContent = "";
  showImageOptions(parseImageOptions(readPref(PREF_IMAGE_EXPORT)));
  imageDialog.classList.add("visible");
  imageDownloadBtn.focus();
}

function closeImageDialog(): void {
  imageDialog.classList.remove("visible");
  imageBars = null;
}

/** The bars drawn with `options`: the score's theme or black on white. */
function renderSelectionImage(options: ImageOptions, bars: BarRange): Promise<RenderedImage> {
  const score = api.score;
  if (!score) return Promise.reject(new Error("No score loaded"));
  const palette = SCORE_THEMES[options.colors === "print" ? "white" : parseScoreTheme(readPref(PREF_SCORE_THEME))];
  return renderBarsSvg({
    api,
    bars,
    width: atContainer.clientWidth,
    colors: palette.colors,
    background: options.transparent ? null : palette.background,
    title: options.title ? { text: imageTitle(score.title, score.artist, bars), color: palette.colors.scoreInfoColor } : null,
  });
}

/** Run `work` with the dialog busy; it answers the success toast's text. */
async function runImageExport(work: () => Promise<{ title: string; detail?: string }>): Promise<void> {
  if (imageBusy) return;
  imageBusy = true;
  imageStatus.textContent = t("image.rendering");
  refreshImageDialog();
  try {
    const done = await work();
    closeImageDialog();
    showToast("success", done.title, done.detail);
  } catch (e) {
    showToast("error", t("image.failed"), e instanceof Error ? e.message : String(e));
  } finally {
    imageBusy = false;
    imageStatus.textContent = "";
    refreshImageDialog();
  }
}

imageDownloadBtn.addEventListener("click", () => {
  const bars = imageBars;
  if (!bars) return;
  const options = imageOptionsFromDialog();
  void runImageExport(async () => {
    const image = await renderSelectionImage(options, bars);
    const blob = options.format === "svg"
      ? new Blob([image.svg], { type: "image/svg+xml" })
      : await svgToPng(image, options.scale);
    const stem = api.score?.title.trim() || (currentFileName ?? "").replace(/\.[^.]+$/, "");
    const name = imageFileName(stem, bars, options.format);
    await saveBlob(blob, name);
    return { title: t("image.saved"), detail: name };
  });
});

imageCopyBtn.addEventListener("click", () => {
  const bars = imageBars;
  if (!bars || !canCopyImage()) return;
  const options = imageOptionsFromDialog();
  // The clipboard is asked within the click, with the PNG still to come.
  const png = renderSelectionImage(options, bars).then((image) => svgToPng(image, options.scale));
  png.catch(() => { /* reported through the clipboard's own failure */ });
  void runImageExport(async () => {
    await copyPng(png);
    return { title: t("image.copied") };
  });
});

imageDialog.addEventListener("change", () => {
  writePref(PREF_IMAGE_EXPORT, JSON.stringify(imageOptionsFromDialog()));
  refreshImageDialog();
});
imageCloseBtn.addEventListener("click", closeImageDialog);
// The global shortcuts skip inputs (the radios here): Escape handled here.
imageDialog.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.stopPropagation();
    closeImageDialog();
  }
});
imageDialog.addEventListener("mousedown", (event) => event.stopPropagation());
api.scoreLoaded.on(closeImageDialog);

// ── Copy the selected bars as ASCII tab (Part 20.2) ──────────────────────────
// Selection menu › Copy as ASCII tab: the selection's track from alphaTab's
// model (so the view's transposition and changed chords are kept), spaced
// by duration, wrapped at Settings › Score & tabs' width (src/asciiTab.ts).

/** Settings › Score & tabs › ASCII tab's width. */
function asciiTabWidth(): number {
  try {
    return clampAsciiTabWidth(browserStorage()?.getItem(PREF_ASCII_TAB_WIDTH));
  } catch {
    return clampAsciiTabWidth(null);
  }
}

/** The staff of `track` with tab: stringed, not drums. */
function tabStaffOf(track: number | null): alphaTab.model.Staff | null {
  if (track === null) return null;
  return api.score?.tracks[track]?.staves.find((staff) => !staff.isPercussion && staff.tuning.length > 0) ?? null;
}

function tabLegend(): Record<TabSign, string> {
  return {
    h: t("tab.legend.h"),
    p: t("tab.legend.p"),
    slideUp: t("tab.legend.slideUp"),
    slideDown: t("tab.legend.slideDown"),
    b: t("tab.legend.b"),
    r: t("tab.legend.r"),
    "~": t("tab.legend.vibrato"),
    x: t("tab.legend.x"),
    ghost: t("tab.legend.ghost"),
    harmonic: t("tab.legend.harmonic"),
  };
}

/** The selection as ASCII tab; `null` when it can't be written. */
function selectionAsciiTab(): string | null {
  const state = selectionState();
  const staff = tabStaffOf(state.track);
  const score = api.score;
  if (copyTabBlock(state) !== null || !staff || !score || state.bars === null) return null;
  const bars = staff.bars.slice(state.bars.firstBar, state.bars.lastBar + 1);
  return asciiTab({
    header: [tabTitle(score.title, score.artist, staff.track.name, state.bars), capoLine(staff.capo, t("tab.capo"))],
    names: lineNames(staff.tuning),
    bars: tabBars(bars, staff.tuning.length),
    width: asciiTabWidth(),
    legend: tabLegend(),
  });
}

/** Put `text` on the clipboard: the async clipboard where the page may use
 * it, else a hidden text area and the copy command (plain HTTP). */
async function copyText(text: string): Promise<void> {
  if (window.isSecureContext && typeof navigator.clipboard?.writeText === "function") {
    await navigator.clipboard.writeText(text);
    return;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "");
  area.style.cssText = "position: fixed; left: -9999px; top: 0;";
  document.body.append(area);
  try {
    area.select();
    if (!document.execCommand("copy")) throw new Error("The browser refused to copy");
  } finally {
    area.remove();
  }
}

function copySelectionTab(): void {
  const text = selectionAsciiTab();
  if (text !== null) void copyTab(text);
}

/** Whether `text` got copied; a toast tells either way. */
async function copyTab(text: string): Promise<boolean> {
  try {
    await copyText(text);
    showToast("success", t("tab.copied"));
    return true;
  } catch (e) {
    showToast("error", t("tab.copyFailed"), e instanceof Error ? e.message : String(e));
    return false;
  }
}

// ── Other positions for the selected bars (Part 20.3) ────────────────────────
// Selection menu › Other positions…: the selection's notes (as the file has
// them) sent to the server, which ranks the ways to play them; a row
// hovered shows on the instrument panel, a click plays it so (view only,
// through the chord picks of 19.2: "↺ Written chords" undoes it too).

const positionsDialog = document.createElement("div");
positionsDialog.id = "positions-dialog";
positionsDialog.setAttribute("role", "dialog");
positionsDialog.setAttribute("aria-label", t("positions.title"));
positionsDialog.hidden = true;
document.body.appendChild(positionsDialog);
positionsDialog.addEventListener("mousedown", (event) => event.stopPropagation());

interface OpenPositions {
  heading: string;
  track: number;
  staff: alphaTab.model.Staff;
  groups: PassageGroup<alphaTab.model.Beat>[];
  state: PositionsState;
}
let openPositions: OpenPositions | null = null;
/** The instrument panel shows a hovered row (not the notes played). */
let positionsPreviewing = false;
/** The preview drew a longer neck than the panel's range. */
let positionsNeckWidened = false;

/** A grace note's place before its beat (ticks: a 64th). */
const GRACE_TICKS = 60;

/** Where each beat of `bars` on `staff` starts: a grace note just before
 * the beat it leads to. */
function passageBeats(staff: alphaTab.model.Staff, bars: BarRange): PassageBeat<alphaTab.model.Beat>[] {
  const found: PassageBeat<alphaTab.model.Beat>[] = [];
  for (const bar of staff.bars.slice(bars.firstBar, bars.lastBar + 1)) {
    for (const voice of bar.voices) {
      voice.beats.forEach((beat, index) => {
        if (beat.isRest) return;
        let graces = 0;
        if (beat.graceType !== alphaTab.model.GraceType.None) {
          for (let next = index; next < voice.beats.length && voice.beats[next].graceType !== alphaTab.model.GraceType.None; next++) graces++;
        }
        found.push({ beat, tick: beatTick(beat) - graces * GRACE_TICKS, notes: chordRewriter.written(beat) });
      });
    }
  }
  return found;
}

/** Seconds from the start of bar `firstBar` to `tick`, each bar at its
 * tempo. */
function secondsFrom(score: alphaTab.model.Score, firstBar: number): (tick: number) => number {
  const starts: number[] = [];
  let elapsed = 0;
  for (let index = firstBar; index < score.masterBars.length; index++) {
    starts.push(elapsed);
    const masterBar = score.masterBars[index];
    const next = score.masterBars[index + 1];
    const length = next ? next.start - masterBar.start : masterBar.calculateDuration();
    elapsed += secondsBetween(length, tempoAt(score, index));
  }
  return (tick) => {
    let index = firstBar;
    while (index + 1 < score.masterBars.length && score.masterBars[index + 1].start <= tick) index++;
    const masterBar = score.masterBars[index];
    const offset = tick - masterBar.start;
    const into = secondsBetween(Math.abs(offset), tempoAt(score, index));
    return (starts[index - firstBar] ?? 0) + (offset < 0 ? -into : into);
  };
}

/** The hammer-ons, pull-offs and legato or shift slides between notes of
 * the passage. */
function passageLinks(groups: PassageGroup<alphaTab.model.Beat>[]): PassageLink[] {
  const refOf = noteRefs(groups);
  const links: PassageLink[] = [];
  for (const group of groups) {
    for (const beat of group.beats) {
      chordRewriter.writtenNotes(beat).forEach((note, index) => {
        const slides = note.slideOutType === alphaTab.model.SlideOutType.Legato || note.slideOutType === alphaTab.model.SlideOutType.Shift;
        const target = note.isHammerPullOrigin ? note.hammerPullDestination : slides ? note.slideTarget : null;
        if (!target) return;
        const from = refOf(beat, index);
        const to = refOf(target.beat, chordRewriter.writtenNotes(target.beat).indexOf(target));
        if (from && to) links.push({ from, to });
      });
    }
  }
  return links;
}

function positionsRewrites(open: OpenPositions, option: PassageOption): BeatRewrite[] {
  return optionRewrites(open.groups, option).map(({ beat, notes }) => ({ at: beatAddress(beat), notes }));
}

function positionsAddresses(open: OpenPositions): BeatAddress[] {
  return open.groups.flatMap((group) => group.beats.map(beatAddress));
}

/** The panel shows the passage's track as strings: a row can be drawn. */
function positionsPreviewable(open: OpenPositions): boolean {
  return !instrumentPanel.hidden && instrumentTrackIndex === open.track && instrumentResolved.view === "strings" && instrumentFretboard !== null;
}

/** Draw `option` (all its notes, with fingers) on the instrument panel. */
function previewPositions(open: OpenPositions, option: PassageOption): void {
  const track = currentInstrumentTrack();
  if (!positionsPreviewable(open) || !track || !instrumentFretboard) return;
  const capo = open.staff.capo;
  const tuning = tuningFromLowest(open.staff.tuning);
  const notes: FingeredNote[] = option.events.flat().map((note) => ({
    string: note.string,
    fret: note.fret + capo,
    pitch: (tuning[note.string - 1] ?? 0) + capo + note.fret,
    finger: note.finger,
  }));
  const top = passageTopFret(notes);
  if (top > instrumentFretboard.frets) {
    // Past the panel's range (Fit): the whole neck while previewing.
    instrumentFretboard = fretboardLayout(instrumentBody.clientWidth, track.tuning.length, Math.max(top, fretCount("full", track)));
    sizeInstrumentSvg(instrumentFretboard.width, instrumentFretboard.height);
    instrumentBase.innerHTML = fretboardSvg(instrumentFretboard, track);
    instrumentScale.innerHTML = "";
    instrumentScaleKey = null;
    positionsNeckWidened = true;
  }
  instrumentOverlay.innerHTML = fretboardPassageSvg(instrumentFretboard, notes);
  instrumentNotesText.textContent = optionName(option);
  positionsPreviewing = true;
}

/** The instrument panel back to the notes played. */
function endPositionsPreview(): void {
  if (!positionsPreviewing) return;
  positionsPreviewing = false;
  if (positionsNeckWidened) {
    positionsNeckWidened = false;
    drawInstrumentBase(currentInstrumentTrack());
  }
  instrumentDrawnKey = null;
  updateInstrumentNotes(instrumentTick);
}

function pickPositions(open: OpenPositions, option: PassageOption): void {
  setChordPicks(
    option.written
      ? withoutBeats(chordPicks, positionsAddresses(open))
      : withPick(chordPicks, { beats: positionsRewrites(open, option) }),
  );
  drawPositionsDialog();
  // The score's change redrew the panel: the row is still hovered.
  positionsPreviewing = false;
  previewPositions(open, option);
}

function drawPositionsDialog(): void {
  const open = openPositions;
  if (!open) return;
  const addresses = positionsAddresses(open);
  renderPositionsDialog(positionsDialog, {
    heading: open.heading,
    names: lineNames(open.staff.tuning),
    state: open.state,
    previewable: positionsPreviewable(open),
    isShown: (option) =>
      option.written
        ? withoutBeats(chordPicks, addresses).length === chordPicks.length
        : isPicked(chordPicks, positionsRewrites(open, option)),
    onHover: (option) => {
      if (option) previewPositions(open, option);
      else endPositionsPreview();
    },
    onPick: (option) => pickPositions(open, option),
    onClose: closePositionsDialog,
  });
  positionsDialog.hidden = false;
}

function closePositionsDialog(): void {
  endPositionsPreview();
  openPositions = null;
  positionsDialog.hidden = true;
  positionsDialog.replaceChildren();
}

async function openPositionsDialog(): Promise<void> {
  const state = selectionState();
  const staff = tabStaffOf(state.track);
  const score = api.score;
  if (copyTabBlock(state) !== null || !staff || !score || state.bars === null || state.track === null) return;
  const bars = state.bars;
  const groups = groupPassage(passageBeats(staff, bars));
  if (groups.length === 0) {
    showToast("info", t("positions.noNotes"));
    return;
  }
  if (groups.length > MAX_PASSAGE_EVENTS) {
    showToast("error", t("positions.tooLong", { count: MAX_PASSAGE_EVENTS }));
    return;
  }
  closeChordPopover();
  closePositionsDialog();
  const own = new Set(groups.flatMap((group) => group.beats));
  const request = passageRequest(
    staff.tuning,
    staff.capo,
    groups,
    secondsFrom(score, bars.firstBar),
    passageLinks(groups),
    neighbourOf(staff, groups[0].tick, -1, own, bars.firstBar),
    neighbourOf(staff, groups[groups.length - 1].tick, 1, own, bars.lastBar),
  );
  const open: OpenPositions = { heading: selectionHeading(state), track: state.track, staff, groups, state: { kind: "loading" } };
  openPositions = open;
  drawPositionsDialog();
  try {
    const res = await postJson("/api/passage/positions", request);
    if (openPositions !== open) return;
    if (!res.ok) {
      const err = await parseApiError(res);
      open.state = { kind: "failed", detail: `${err.error}: ${err.detail}` };
    } else {
      open.state = { kind: "ready", options: (await res.json() as PassagePositions).options };
    }
  } catch (e) {
    if (openPositions !== open) return;
    open.state = { kind: "failed", detail: e instanceof Error ? e.message : String(e) };
  }
  drawPositionsDialog();
}

// Escape closes it first (before the page's own Escape).
document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || openPositions === null) return;
  closePositionsDialog();
  event.stopPropagation();
}, true);
api.scoreLoaded.on(closePositionsDialog);

// ── Find this passage (Part 20.5) ────────────────────────────────────────────
// Selection menu › Find this melody… / Find these bars…: the selected bars'
// melody, or the bars themselves, searched in Library › Search. The melody (the
// server reads it as the index does: the top note of each beat, voice by
// voice, as written) is searched in Library › Search, longest runs first.

// Whether there's an index to search, known before the Library is shown
// (a score opened straight away).
void fetchIndexStatus().then((status) => {
  if (indexStatus === null) indexStatus = status;
});

async function findPassage(): Promise<void> {
  const state = selectionState();
  const { bars, track } = state;
  if (findPassageBlock(state) !== null || bars === null || track === null || !currentScoreId) return;
  const first = bars.firstBar + 1;
  const last = bars.lastBar + 1;
  try {
    const res = await fetch(`/api/score/${currentScoreId}/passage/melody?track=${track}&first=${first}&last=${last}`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", t("passage.failed"), err.detail || err.error);
      return;
    }
    const melody = await res.json() as { passage: string; notes: number; family: string };
    // A voice of 2 notes at least: one note alone matches everything.
    if (!melody.passage.split("|").some((line) => line.length >= 2)) {
      showToast("info", t("passage.none"));
      return;
    }
    const heading = selectionHeading(state);
    const title = api.score?.title.trim() || (currentFileName ?? "").replace(/\.[^.]+$/, "");
    searchForPassage({
      kind: "melody",
      passage: melody.passage,
      notes: melody.notes,
      path: currentScorePath,
      track,
      first,
      last,
      label: title ? `${title} · ${heading}` : heading,
      family: melody.family,
    });
  } catch (e) {
    showToast("error", t("passage.failed"), e instanceof Error ? e.message : String(e));
  }
}

/** Selection menu › Find these bars…: the selected bars (every note, as
 * the index reads bars) searched in Library › Search, longest runs of
 * bars first. */
async function findBars(): Promise<void> {
  const state = selectionState();
  const { bars, track } = state;
  if (findBarsBlock(state) !== null || bars === null || track === null || !currentScoreId) return;
  const first = bars.firstBar + 1;
  const last = bars.lastBar + 1;
  try {
    const res = await fetch(`/api/score/${currentScoreId}/passage/bars?track=${track}&first=${first}&last=${last}`);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", t("passage.failed"), err.detail || err.error);
      return;
    }
    const found = await res.json() as { bars: string; with_notes: number; family: string };
    if (found.with_notes === 0) {
      showToast("info", t("passage.noBars"));
      return;
    }
    const heading = selectionHeading(state);
    const title = api.score?.title.trim() || (currentFileName ?? "").replace(/\.[^.]+$/, "");
    searchForPassage({
      kind: "bars",
      passage: found.bars,
      notes: found.with_notes,
      path: currentScorePath,
      track,
      first,
      last,
      label: title ? `${title} · ${heading}` : heading,
      family: found.family,
    });
  } catch (e) {
    showToast("error", t("passage.failed"), e instanceof Error ? e.message : String(e));
  }
}

// ── Practice this: the dialog (Part 20.6) ────────────────────────────────────
// Selection menu › Practice this…: start, target, step and passes, the last
// ones used remembered; Start runs the ramp (see "Practice this" above).
const PREF_PRACTICE_RAMP = "practiceRamp";
const practiceDialog    = document.getElementById("practice-dialog") as HTMLFormElement;
const practicePlace     = document.getElementById("practice-place")!;
const practiceStart     = document.getElementById("practice-start") as HTMLInputElement;
const practiceTarget    = document.getElementById("practice-target") as HTMLInputElement;
const practiceStep      = document.getElementById("practice-step") as HTMLInputElement;
const practiceEvery     = document.getElementById("practice-every") as HTMLInputElement;
const practicePasses    = document.getElementById("practice-passes")!;
const practicePlan      = document.getElementById("practice-plan")!;
const practiceGoBtn     = document.getElementById("practice-go") as HTMLButtonElement;
const practiceCloseBtn  = document.getElementById("practice-close-btn") as HTMLButtonElement;

/** The dialog's values, kept in range (an empty field takes its default). */
function practiceFromDialog(): RampSettings {
  const read = (input: HTMLInputElement): number | undefined => (input.value.trim() === "" ? undefined : input.valueAsNumber);
  return clampRamp({ start: read(practiceStart), target: read(practiceTarget), step: read(practiceStep), every: read(practiceEvery) });
}

/** "pass(es)" after Every, and on which pass the target comes. */
function refreshPracticePlan(): void {
  const settings = practiceFromDialog();
  practicePasses.textContent = t("practice.passes", { count: settings.every });
  const passes = passesToTarget(settings);
  practicePlan.textContent = passes === 0 ? t("practice.plan.now") : t("practice.plan", { pass: passes + 1 });
}

function openPracticeDialog(): void {
  const state = selectionState();
  if (practiceBlock(state) !== null || state.bars === null) return;
  const settings = parseRampSettings(readPref(PREF_PRACTICE_RAMP));
  practiceStart.value = String(settings.start);
  practiceTarget.value = String(settings.target);
  practiceStep.value = String(settings.step);
  practiceEvery.value = String(settings.every);
  practicePlace.textContent = selectionHeading(state);
  refreshPracticePlan();
  practiceDialog.classList.add("visible");
  practiceGoBtn.focus();
}

function closePracticeDialog(): void {
  practiceDialog.classList.remove("visible");
}

practiceDialog.addEventListener("input", refreshPracticePlan);
practiceDialog.addEventListener("submit", (event) => {
  event.preventDefault();
  const settings = practiceFromDialog();
  writePref(PREF_PRACTICE_RAMP, JSON.stringify(settings));
  closePracticeDialog();
  startPractice(settings);
});
practiceCloseBtn.addEventListener("click", closePracticeDialog);
// The global shortcuts skip inputs (the numbers here): Escape handled here.
practiceDialog.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.stopPropagation();
    closePracticeDialog();
  }
});
practiceDialog.addEventListener("mousedown", (event) => event.stopPropagation());
api.scoreLoaded.on(closePracticeDialog);

document.addEventListener("mousedown", () => {
  if (lickDialog.classList.contains("visible")) closeLickDialog();
});

/** Render only `track` (the sidebar's checkboxes follow); `false` when the
 * score hasn't it. */
function showOnlyTrack(track: number): boolean {
  const score = api.score;
  const scoreTrack = score?.tracks[track];
  if (!score || !scoreTrack) return false;
  trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").forEach((checkbox) => {
    checkbox.checked = parseInt(checkbox.dataset.index ?? "-1", 10) === track;
  });
  if (!showsOnlyTrack(api.tracks.map((rendered) => rendered.index), track)) {
    renderShownTracks([scoreTrack]);
  }
  return true;
}

/** Show a lick of the loaded score: its track alone, then (once rendered
 * and timed) its bars looped and scrolled to. */
function showLick(lick: BarsToShow): void {
  if (!showOnlyTrack(lick.track)) {
    showToast("error", "Lick not found", `The score has no track ${lick.track + 1} any more`);
    return;
  }
  rangeTrack = lick.track;
  // The instrument shows the lick's track, even over one picked before.
  instrumentTrackChosen = false;
  followShownTracks();
  lickToLoop = lick;
  tryLoopLick();
}

function tryLoopLick(): void {
  const lick = lickToLoop;
  if (!lick || tickCacheStale || !api.tickCache || renderInProgress) return;
  if (!showsOnlyTrack(api.tracks.map((rendered) => rendered.index), lick.track)) return;
  lickToLoop = null;
  const barCount = api.score?.masterBars.length ?? 0;
  if (lick.last_bar >= barCount) {
    showToast("error", "Lick not found", `The score has ${barCount} bars, the lick ends at bar ${lick.last_bar + 1}`);
    return;
  }
  applyLoopBars({ firstBar: lick.first_bar, lastBar: lick.last_bar });
  jumpToMeasure(lick.first_bar + 1);
}

// Registered after the main `scoreLoaded` handler, so the track list exists.
api.scoreLoaded.on(() => {
  const lick = pendingLick;
  pendingLick = null;
  if (lick) showLick(lick);
});
api.postRenderFinished.on(tryLoopLick);
api.midiLoaded.on(tryLoopLick);

async function openLick(lick: BarsToShow): Promise<void> {
  const tab = findByPath(tabs, lick.path);
  if (tab && scoreReady && tab.sessionId === currentScoreId) {
    // Already loaded: show its tab, then the lick.
    await switchTo({ kind: "score", key: tab.key });
    showLick(lick);
    return;
  }
  // Loaded by its tab (or a new one); the lick wins over what the tab
  // remembered.
  pendingLick = lick;
  if (!(await openFilePath(lick.path))) pendingLick = null;
}

async function loadLicks(): Promise<void> {
  try {
    const res = await fetch("/api/licks");
    if (!res.ok) return;
    licks = await res.json() as LickView[];
  } catch {
    return;
  }
  renderLicks();
}

function renderLicks(): void {
  const ofKind = filterLicks(licks, lickFilter);
  const query = favoritesQuery();
  const shown = withWantedTags(searchLicks(ofKind, query.text), query);
  licksCountEl.textContent = sectionCount(shown.length, licks.length);
  for (const button of licksFilterButtons) {
    button.setAttribute("aria-pressed", String(button.dataset.filter === lickFilter));
  }
  licksList.innerHTML = "";
  if (shown.length === 0) renderSavedEmpty(licksList, ofKind.length === 0 ? licksEmptyText(lickFilter) : "No match");
  renderGrouped(licksList, shown, foldedLickGroups, buildLickRow);
}

function buildLickRow(lick: LickView): HTMLDivElement {
  const row = document.createElement("div");
  row.className = "saved-row";
  row.classList.toggle("missing", !lick.exists);
  row.append(rowCover(lick.cover));
  const open = document.createElement("button");
  open.className = "saved-open";
  open.title = displayPath(lick.path);
  const title = document.createElement("span");
  const badge = document.createElement("span");
  badge.className = "lick-kind-badge";
  badge.textContent = lick.kind === "riff" ? "RIFF" : "LICK";
  title.append(badge, document.createTextNode(lickTitle(lick)));
  const sub = document.createElement("span");
  sub.className = "saved-sub";
  sub.textContent = lickSubtitle(lick);
  open.append(title, sub);
  row.append(open);
  if (lick.exists) {
    open.addEventListener("click", () => void openLick(lick));
  } else {
    open.disabled = true;
    const missing = document.createElement("span");
    missing.className = "saved-missing";
    missing.textContent = "File not found";
    open.append(missing);
    const findButton = savedAction("Find", "Look for the moved file in the library", () => {
      void findLick(lick, row);
    });
    const blocker = lickFindBlocker(lick);
    if (blocker) {
      findButton.disabled = true;
      findButton.title = blocker;
    }
    row.append(findButton);
  }
  if (lick.exists) {
    row.append(savedAction(t("abc.lick"), t("abc.lick.title"), () => void copyLickAbc(lick)));
  }
  row.append(savedAction(lick.exists ? "✕" : "Remove", `Remove this ${lick.kind}`, () => void removeLick(lick.id)));
  return row;
}

async function removeLick(id: number): Promise<void> {
  try {
    const res = await postJson("/api/licks/remove", { id });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Removing failed: ${err.error}`, err.detail);
      return;
    }
    await loadLicks();
  } catch (e) {
    showToast("error", "Removing failed", e instanceof Error ? e.message : String(e));
  }
}

/** Show where a lick's moved file may be, under its row. */
async function findLick(lick: LickView, row: HTMLElement): Promise<void> {
  const previous = row.nextElementSibling;
  if (previous?.classList.contains("saved-candidates")) previous.remove();
  const box = document.createElement("div");
  box.className = "saved-candidates";
  box.textContent = "Looking in the library…";
  row.after(box);
  try {
    const res = await fetch(`/api/licks/find?${new URLSearchParams({ id: String(lick.id) })}`);
    if (!res.ok) {
      const err = await parseApiError(res);
      box.textContent = `Find failed: ${err.error}`;
      return;
    }
    const { candidates } = await res.json() as { candidates: FindCandidate[] };
    box.textContent = "";
    if (candidates.length === 0) {
      const note = document.createElement("span");
      note.className = "saved-note";
      note.textContent = "No match in the library (Re-index after moving files)";
      box.append(note);
      return;
    }
    for (const candidate of candidates) {
      const pick = document.createElement("button");
      pick.className = "saved-candidate";
      pick.textContent = `${candidateLabel(candidate)} · ${displayPath(candidate.path)}`;
      pick.title = `Move this file's licks and riffs to ${displayPath(candidate.path)}`;
      pick.addEventListener("click", () => void moveLicks(lick.id, candidate.path));
      box.append(pick);
    }
  } catch (e) {
    box.textContent = `Find failed: ${e instanceof Error ? e.message : String(e)}`;
  }
}

async function moveLicks(id: number, to: string): Promise<void> {
  try {
    const res = await postJson("/api/licks/move", { id, to });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `Moving failed: ${err.error}`, err.detail);
      return;
    }
    const { moved } = await res.json() as { moved: number };
    showToast("success", moved === 1 ? "1 lick/riff moved" : `${moved} licks/riffs moved`, to);
    await loadLicks();
  } catch (e) {
    showToast("error", "Moving failed", e instanceof Error ? e.message : String(e));
  }
}

favoritesGroup.value = parseGroupBy(readPref(PREF_FAVORITES_GROUP));
favoritesGroup.addEventListener("change", () => {
  writePref(PREF_FAVORITES_GROUP, favoritesGroup.value);
  foldedFavoriteGroups.clear();
  foldedLickGroups.clear();
  renderFavoritesAndLicks();
});

favoritesSearchInput.addEventListener("input", () => {
  renderFavoritesAndLicks();
  favoritesList.scrollTop = 0;
  licksList.scrollTop = 0;
});

for (const button of licksFilterButtons) {
  button.addEventListener("click", (event) => {
    // Their own click only (they sit in the panel header).
    event.preventDefault();
    event.stopPropagation();
    const filter = button.dataset.filter;
    lickFilter = filter === "lick" || filter === "riff" ? filter : "all";
    renderLicks();
  });
}

// ── Analysis JSON export (Part 8.3) ──────────────────────────────────────────
const repeatsJsonBtn = document.getElementById("repeats-json-btn") as HTMLButtonElement;
const formJsonBtn    = document.getElementById("form-json-btn")    as HTMLButtonElement;
const findJsonBtn    = document.getElementById("find-json-btn")    as HTMLButtonElement;

function downloadJson(data: unknown, filename: string): void {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: "application/json" });
  saveBlob(blob, filename).catch((e: unknown) =>
    showToast("error", t("download.failed"), e instanceof Error ? e.message : String(e)),
  );
}

function jsonFilename(suffix: string): string {
  const title = document.title.replace(/[^\w\-]/g, "_").replace(/_+/g, "_").replace(/^_|_$/g, "");
  return `${title || "score"}_${suffix}.json`;
}

repeatsJsonBtn.addEventListener("click", () => {
  if (repeatsData) downloadJson(repeatsData, jsonFilename("repeats"));
});

formJsonBtn.addEventListener("click", () => {
  if (formData) downloadJson(formData, jsonFilename("form"));
});

findJsonBtn.addEventListener("click", () => {
  if (fingeringData) downloadJson(fingeringData, jsonFilename("fingering"));
});

// ── SVG export (Part 8.4) ────────────────────────────────────────────────────
const saveasSvgBtn = document.getElementById("saveas-svg") as HTMLButtonElement;

function getTopLevelSvgs(): SVGSVGElement[] {
  const container = document.getElementById("alphatab")!;
  return Array.from(container.querySelectorAll<SVGSVGElement>("svg")).filter(
    (svg) => !svg.parentElement?.closest("svg")
  );
}

function mergeSvgs(svgs: SVGSVGElement[]): string {
  const ns = "http://www.w3.org/2000/svg";
  const serializer = new XMLSerializer();

  if (svgs.length === 0) return "";
  if (svgs.length === 1) return serializer.serializeToString(svgs[0]);

  // Collect per-SVG dimensions from viewBox or bounding rect
  const dims = svgs.map((svg) => {
    const vb = svg.viewBox.baseVal;
    return {
      w: vb.width  > 0 ? vb.width  : svg.getBoundingClientRect().width,
      h: vb.height > 0 ? vb.height : svg.getBoundingClientRect().height,
    };
  });

  const totalH = dims.reduce((s, d) => s + d.h, 0);
  const maxW   = dims.reduce((m, d) => Math.max(m, d.w), 0);

  // Build merged SVG by extracting inner markup from each SVG and wrapping in
  // a translated <g>. IDs within each group are prefixed to avoid conflicts.
  let out = `<svg xmlns="${ns}" xmlns:xlink="http://www.w3.org/1999/xlink"`;
  out += ` width="${maxW}" height="${totalH}"`;
  out += ` viewBox="0 0 ${maxW} ${totalH}">`;

  let yOffset = 0;
  svgs.forEach((svg, i) => {
    // Serialize full SVG string then pull out its inner content.
    let inner = serializer.serializeToString(svg);
    // Strip outer <svg …> wrapper
    inner = inner.replace(/^<svg[^>]*>/, "").replace(/<\/svg>$/, "");
    // Prefix every id= and url(#…) reference with "p{i}_" to avoid conflicts
    const prefix = `p${i}_`;
    inner = inner.replace(/\bid="([^"]+)"/g, `id="${prefix}$1"`);
    inner = inner.replace(/url\(#([^)]+)\)/g, `url(#${prefix}$1)`);
    inner = inner.replace(/xlink:href="#([^"]+)"/g, `xlink:href="#${prefix}$1"`);
    inner = inner.replace(/href="#([^"]+)"/g, `href="#${prefix}$1"`);
    out += `<g transform="translate(0,${yOffset})">${inner}</g>`;
    yOffset += dims[i].h;
  });

  out += `</svg>`;
  return out;
}

/** The score as drawn, in one SVG; null when there's none. */
function shownSvg(): string | null {
  if (engineSwitch.current === "guitar-io") {
    const { mainGlyphColor, staffLineColor } = SCORE_THEMES[parseScoreTheme(readPref(PREF_SCORE_THEME))].colors;
    return ourRenderer.svgDocument(mainGlyphColor, staffLineColor);
  }
  const svgs = getTopLevelSvgs();
  return svgs.length === 0 ? null : mergeSvgs(svgs);
}

function downloadSvg(): void {
  const svgStr = shownSvg();
  if (svgStr === null) {
    showToast("error", "No SVG content", "Make sure a score is loaded and fully rendered.");
    return;
  }
  const blob = new Blob([svgStr], { type: "image/svg+xml" });
  const stem = document.title.replace(/[^\w\-]/g, "_").replace(/_+/g, "_").replace(/^_|_$/g, "") || "score";
  saveBlob(blob, `${stem}.svg`)
    .then(() => showToast("success", "SVG saved", `${stem}.svg`))
    .catch((e: unknown) =>
      showToast("error", t("download.failed"), e instanceof Error ? e.message : String(e)),
    );
}

saveasSvgBtn.addEventListener("click", downloadSvg);

// ── MIDI export (Part 18) ────────────────────────────────────────────────────
// The server writes the file (the Rust writer): repeats unrolled, the tab's
// transposition applied, the written tempo (not the practice speed), no
// metronome or count-in, the lyrics when asked. `src/midiExport.ts` builds
// the request and the file name.
const saveasMidiBtn = document.getElementById("saveas-midi") as HTMLButtonElement;
const midiDialog    = document.getElementById("midi-dialog")!;
const midiTrackList = document.getElementById("midi-track-list")!;
const midiSummary   = document.getElementById("midi-summary")!;
const midiAll       = document.getElementById("midi-all") as HTMLButtonElement;
const midiNone      = document.getElementById("midi-none") as HTMLButtonElement;
const midiLyrics    = document.getElementById("midi-lyrics") as HTMLInputElement;
const midiMixerWrap = document.getElementById("midi-mixer-wrap")!;
const midiMixer     = document.getElementById("midi-mixer") as HTMLInputElement;
const midiDownload  = document.getElementById("midi-download-btn") as HTMLButtonElement;
const midiClose     = document.getElementById("midi-close-btn") as HTMLButtonElement;
const midiLyricsFrom = document.getElementById("midi-lyrics-from") as HTMLInputElement;

/** The checked tracks, in the dialog's order (the view's). */
function midiPickedTracks(): number[] {
  return [...midiTrackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]:checked")]
    .map((box) => parseInt(box.dataset.index ?? "-1", 10));
}

function updateMidiSummary(): void {
  const picked = midiPickedTracks();
  midiDownload.disabled = picked.length === 0;
  // Lyrics only from a picked track that sings (its own, or as shown).
  const singing = singingTracks(trackInfos, new Set(), exportLyricsFrom("midi-lyrics-from"));
  midiLyrics.disabled = !picked.some((index) => singing.has(index));
  midiLyricsFrom.disabled = midiLyrics.disabled || !midiLyrics.checked;
  const parts = [picked.length === 0 ? t("midi.pickOne") : t("midi.summary", { count: picked.length })];
  if (transposeSemitones !== 0) parts.push(t("midi.transposed", { label: transposeLabel(transposeSemitones) }));
  midiSummary.textContent = parts.join(" · ");
}

/** The active tab's mixer. */
function currentMix(): MixerState {
  return activeScoreTab(tabs)?.mix ?? EMPTY_MIX;
}

/** Whether the export takes the mixer: it changed something, and it's
 * asked. */
function midiUsesMixer(): boolean {
  return !midiMixerWrap.hidden && midiMixer.checked;
}

/** Check the shown tracks; with the mixer muting or soloing some, the
 * tracks heard instead (hidden tracks play too). */
function checkMidiTracks(): void {
  const shown = new Set(api.tracks.map((track) => track.index));
  const mix = currentMix();
  const count = api.score?.tracks.length ?? 0;
  const heard = midiUsesMixer() && Array.from({ length: count }, (_, index) => index).some((index) => isSilenced(mix, index));
  midiTrackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").forEach((box) => {
    const index = parseInt(box.dataset.index ?? "-1", 10);
    box.checked = heard ? !isSilenced(mix, index) : shown.has(index);
  });
  updateMidiSummary();
}

/** Every track in the view's order, the shown ones checked (or those heard,
 * see `checkMidiTracks`). */
function openMidiDialog(): void {
  const score = api.score;
  if (!score) return;
  const singing = singingTracks(trackInfos);
  midiMixerWrap.hidden = Object.keys(currentMix()).length === 0;
  midiMixer.checked = true;
  midiTrackList.innerHTML = "";
  for (const track of inOrder(score.tracks, trackOrder)) {
    const label = document.createElement("label");
    const box = document.createElement("input");
    box.type = "checkbox";
    box.dataset.index = String(track.index);
    box.addEventListener("change", updateMidiSummary);
    const name = document.createElement("span");
    const mark = track.isPercussion ? " 🥁" : singing.has(track.index) ? " 🎤" : "";
    name.textContent = `${track.name}${mark}`;
    name.title = track.name;
    label.append(box, name);
    midiTrackList.append(label);
  }
  checkMidiTracks();
  midiDialog.classList.add("visible");
}

function closeMidiDialog(): void {
  midiDialog.classList.remove("visible");
}

function setAllMidiTracks(checked: boolean): void {
  midiTrackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").forEach((box) => { box.checked = checked; });
  updateMidiSummary();
}

async function downloadMidi(): Promise<void> {
  const score = api.score;
  const id = currentScoreId;
  const picked = midiPickedTracks();
  if (!score || !id || picked.length === 0) return;
  const title = score.title.trim() || (currentFileName ?? "").replace(/\.[^.]+$/, "");
  const fileName = midiFileName(title, picked.map((index) => score.tracks[index]?.name ?? ""));
  const mix = midiUsesMixer() ? exportMix(currentMix(), picked) : [];
  const request = midiRequest(
    picked, midiLyrics.checked, transposeSemitones, singingTracks(trackInfos), mix,
    exportLyricsFrom("midi-lyrics-from"),
  );
  midiDownload.disabled = true;
  try {
    const res = await postJson(`/api/score/${id}/extract`, request);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `${t("midi.failed")}: ${err.error}`, err.detail);
      return;
    }
    await saveBlob(await res.blob(), fileName);
    showToast("success", t("midi.saved"), fileName);
    showLyricsNotice(res);
    closeMidiDialog();
  } catch (e) {
    showToast("error", t("midi.failed"), e instanceof Error ? e.message : String(e));
  } finally {
    midiDownload.disabled = midiPickedTracks().length === 0;
  }
}

saveasMidiBtn.addEventListener("click", openMidiDialog);
midiAll.addEventListener("click", () => setAllMidiTracks(true));
midiNone.addEventListener("click", () => setAllMidiTracks(false));
midiMixer.addEventListener("change", checkMidiTracks);
midiLyrics.addEventListener("change", updateMidiSummary);
midiLyricsFrom.addEventListener("change", updateMidiSummary);
midiDownload.addEventListener("click", () => void downloadMidi());
midiClose.addEventListener("click", closeMidiDialog);
// Its track list belongs to the score it was opened on.
api.scoreLoaded.on(closeMidiDialog);

// ── ASCII tab export (Part 20.7) ─────────────────────────────────────────────
// ⋯ › Export ASCII tab…: one whole track as text, from alphaTab's model like
// the selection's copy (20.2), with its sections, repeats and changes.
const saveasTabBtn = document.getElementById("saveas-tab") as HTMLButtonElement;
const tabDialog    = document.getElementById("tab-dialog")!;
const tabTrackList = document.getElementById("tab-track-list")!;
const tabNoTrack   = document.getElementById("tab-export-none")!;
const tabDownload  = document.getElementById("tab-download-btn") as HTMLButtonElement;
const tabCopy      = document.getElementById("tab-copy-btn") as HTMLButtonElement;
const tabClose     = document.getElementById("tab-close-btn") as HTMLButtonElement;

/** The staff to write `track` from; `null` for drums, keys and voice.
 * (Guitar Pro gives pianos strings too.) */
function exportStaffOf(track: alphaTab.model.Track): alphaTab.model.Staff | null {
  return isPianoTrack(track) ? null : tabStaffOf(track.index);
}

/** Every track in the view's order, those without tab greyed out; the first
 * shown one with tab is picked, else the first with tab. */
function openTabDialog(): void {
  const score = api.score;
  if (!score) return;
  const tracks = inOrder(score.tracks, trackOrder);
  const shown = new Set(api.tracks.map((track) => track.index));
  const withTab = tracks.filter((track) => exportStaffOf(track) !== null);
  const picked = withTab.find((track) => shown.has(track.index)) ?? withTab[0];
  tabTrackList.replaceChildren(...tracks.map((track) => {
    const label = document.createElement("label");
    const choice = document.createElement("input");
    choice.type = "radio";
    choice.name = "tab-track";
    choice.value = String(track.index);
    choice.disabled = !withTab.includes(track);
    choice.checked = track === picked;
    const name = document.createElement("span");
    name.textContent = track.name;
    label.title = choice.disabled ? t("tab.export.noTab") : track.name;
    label.append(choice, name);
    return label;
  }));
  tabNoTrack.hidden = picked !== undefined;
  tabDownload.disabled = tabCopy.disabled = picked === undefined;
  tabDialog.classList.add("visible");
}

function closeTabDialog(): void {
  tabDialog.classList.remove("visible");
}

/** The picked track as text; `null` without one. */
function pickedTrackTab(): { text: string; fileName: string } | null {
  const score = api.score;
  const picked = tabTrackList.querySelector<HTMLInputElement>("input:checked");
  const track = picked ? score?.tracks[Number(picked.value)] : undefined;
  const staff = track ? exportStaffOf(track) : null;
  if (!score || !track || !staff) return null;
  const title = score.title.trim() || (currentFileName ?? "").replace(/\.[^.]+$/, "");
  const text = asciiTab({
    header: [tabTitle(title, score.artist, track.name, null), capoLine(staff.capo, t("tab.capo")), openingLine(score)],
    names: lineNames(staff.tuning),
    bars: tabBars(staff.bars, staff.tuning.length),
    width: asciiTabWidth(),
    legend: tabLegend(),
    track: { signs: barSigns(score), rest: t("tab.rest") },
  });
  return { text, fileName: trackFileName(title, track.name, "txt") };
}

saveasTabBtn.addEventListener("click", openTabDialog);
tabClose.addEventListener("click", closeTabDialog);
tabCopy.addEventListener("click", () => {
  const tab = pickedTrackTab();
  if (tab) void copyTab(tab.text).then((copied) => { if (copied) closeTabDialog(); });
});
tabDownload.addEventListener("click", () => {
  const tab = pickedTrackTab();
  if (!tab) return;
  saveBlob(new Blob([tab.text], { type: "text/plain;charset=utf-8" }), tab.fileName)
    .then(() => {
      showToast("success", t("tab.saved"), tab.fileName);
      closeTabDialog();
    })
    .catch((e: unknown) => showToast("error", t("download.failed"), e instanceof Error ? e.message : String(e)));
});
// Its track list belongs to the score it was opened on.
api.scoreLoaded.on(closeTabDialog);

// ── ABC export and paste (Roadmap-abc phase 4) ───────────────────────────────
// ⋯ › Export ABC…: the melody the server writes, shown with what it leaves
// out. ＋ Paste ABC: a tune typed or pasted, opened like an uploaded file.
const saveasAbcBtn  = document.getElementById("saveas-abc") as HTMLButtonElement;
const abcDialog     = document.getElementById("abc-dialog")!;
const abcTrackList  = document.getElementById("abc-track-list")!;
const abcText       = document.getElementById("abc-text") as HTMLTextAreaElement;
const abcLosses     = document.getElementById("abc-losses")!;
const abcDownload   = document.getElementById("abc-download-btn") as HTMLButtonElement;
const abcCopy       = document.getElementById("abc-copy-btn") as HTMLButtonElement;
/** Only the latest request's answer is shown. */
let abcRequest = 0;

async function fetchAbc(url: string): Promise<AbcText | null> {
  try {
    const res = await fetch(url);
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", `${t("abc.failed")}: ${err.error}`, err.detail);
      return null;
    }
    return await res.json() as AbcText;
  } catch (e) {
    showToast("error", t("abc.failed"), e instanceof Error ? e.message : String(e));
    return null;
  }
}

async function copyAbc(text: string, detail?: string): Promise<boolean> {
  try {
    await copyText(text);
    showToast("success", t("abc.copied"), detail);
    return true;
  } catch (e) {
    showToast("error", t("abc.failed"), e instanceof Error ? e.message : String(e));
    return false;
  }
}

/** The picked track; `null` for all of them. */
function pickedAbcTrack(): number | null {
  const value = abcTrackList.querySelector<HTMLInputElement>("input:checked")?.value;
  return value ? Number(value) : null;
}

async function showAbc(): Promise<void> {
  if (!currentScoreId) return;
  const request = ++abcRequest;
  abcText.value = "";
  abcLosses.replaceChildren();
  abcDownload.disabled = abcCopy.disabled = true;
  const written = await fetchAbc(abcUrl(currentScoreId, pickedAbcTrack()));
  if (request !== abcRequest || !written) return;
  abcText.value = written.text;
  const heading = document.createElement("div");
  heading.textContent = written.losses.length ? t("abc.export.losses") : t("abc.export.complete");
  const list = document.createElement("ul");
  list.replaceChildren(...written.losses.map((loss) => {
    const item = document.createElement("li");
    item.textContent = lossLabel(loss);
    return item;
  }));
  abcLosses.replaceChildren(heading, list);
  abcDownload.disabled = abcCopy.disabled = false;
}

function openAbcDialog(): void {
  const score = api.score;
  if (!score) return;
  const choice = (value: string, text: string, disabled: boolean) => {
    const label = document.createElement("label");
    const input = document.createElement("input");
    input.type = "radio";
    input.name = "abc-track";
    input.value = value;
    input.disabled = disabled;
    input.checked = value === "";
    const name = document.createElement("span");
    name.textContent = text;
    label.title = disabled ? t("abc.export.drums") : text;
    label.append(input, name);
    return label;
  };
  abcTrackList.replaceChildren(
    choice("", t("abc.export.all"), false),
    ...inOrder(score.tracks, trackOrder).map((track) =>
      choice(String(track.index), track.name, track.staves.every((staff) => staff.isPercussion))),
  );
  abcDialog.classList.add("visible");
  void showAbc();
}

function closeAbcDialog(): void {
  abcRequest++;
  abcDialog.classList.remove("visible");
}

saveasAbcBtn.addEventListener("click", openAbcDialog);
abcTrackList.addEventListener("change", () => void showAbc());
document.getElementById("abc-close-btn")!.addEventListener("click", closeAbcDialog);
abcCopy.addEventListener("click", () => {
  void copyAbc(abcText.value).then((copied) => { if (copied) closeAbcDialog(); });
});
abcDownload.addEventListener("click", () => {
  const score = api.score;
  if (!score) return;
  const picked = pickedAbcTrack();
  const title = score.title.trim() || (currentFileName ?? "").replace(/\.[^.]+$/, "");
  const fileName = trackFileName(title, picked === null ? "" : score.tracks[picked]?.name ?? "", "abc");
  saveBlob(new Blob([abcText.value], { type: "text/vnd.abc;charset=utf-8" }), fileName)
    .then(() => {
      showToast("success", t("abc.saved"), fileName);
      closeAbcDialog();
    })
    .catch((e: unknown) => showToast("error", t("download.failed"), e instanceof Error ? e.message : String(e)));
});
// Its tracks belong to the score it was opened on.
api.scoreLoaded.on(closeAbcDialog);

async function copyLickAbc(lick: LickView): Promise<void> {
  const written = await fetchAbc(lickAbcUrl(lick.id));
  if (!written) return;
  const lost = lossSummary(written.losses);
  await copyAbc(written.text, lost ? `${t("abc.export.losses")} ${lost}` : t("abc.export.complete"));
}

const pasteDialog = document.getElementById("paste-abc-dialog") as HTMLFormElement;
const pasteText   = document.getElementById("paste-abc-text") as HTMLTextAreaElement;

function closePasteDialog(): void {
  pasteDialog.classList.remove("visible");
}

document.getElementById("paste-abc-btn")!.addEventListener("click", () => {
  pasteDialog.classList.add("visible");
  pasteText.focus();
});
document.getElementById("paste-abc-close-btn")!.addEventListener("click", closePasteDialog);
pasteDialog.addEventListener("keydown", (event) => {
  if (event.key === "Escape") closePasteDialog();
  // Typing isn't a shortcut.
  event.stopPropagation();
});
pasteDialog.addEventListener("submit", (event) => {
  event.preventDefault();
  const text = pasteText.value.trim();
  if (!text) return;
  void uploadFile(new File([`${text}\n`], pastedFileName(text))).then((opened) => {
    if (!opened) return; // kept to be corrected
    pasteText.value = "";
    closePasteDialog();
  });
});

// ── Format conversion download (Part 8.2) ────────────────────────────────────
// Links in the score bar's ⋯ menu, pointed at the open score.
const saveasGp5      = document.getElementById("saveas-gp5") as HTMLAnchorElement;
const saveasGpx      = document.getElementById("saveas-gpx") as HTMLAnchorElement;
const saveasPdf      = document.getElementById("saveas-pdf") as HTMLAnchorElement;
const saveasLy       = document.getElementById("saveas-ly") as HTMLAnchorElement;
const saveasLyricsFrom = document.getElementById("saveas-lyrics-from") as HTMLInputElement;

/** Point the links at the open score, with the lyrics as shown when its
 * menu checkbox asks. */
function updateSaveasLinks(): void {
  if (!currentScoreId) return;
  const pairs = lyricsFromQuery(exportLyricsFrom("saveas-lyrics-from"));
  saveasGp5.href = downloadUrl(currentScoreId, "gp5", [], pairs);
  saveasGpx.href = downloadUrl(currentScoreId, "gpx", [], pairs);
  const shown = api.tracks.map((track) => track.index);
  saveasPdf.href = downloadUrl(currentScoreId, "pdf", shown, pairs);
  saveasLy.href = downloadUrl(currentScoreId, "ly", shown, pairs);
}
saveasLyricsFrom.addEventListener("change", updateSaveasLinks);
// The PDF and the LilyPond file have the tracks shown at that time.
document.getElementById("actions-menu")!.addEventListener("toggle", updateSaveasLinks);

// The desktop app's webview can't download a link: fetch the file and
// have the app save it.
for (const link of [saveasGp5, saveasGpx, saveasPdf, saveasLy]) {
  link.addEventListener("click", (event) => {
    if (!inDesktopApp() || link.getAttribute("href") === "#") return;
    event.preventDefault();
    void saveLinkTarget(link.href);
  });
}

async function saveLinkTarget(url: string): Promise<void> {
  try {
    const failed = await saveFromUrl(url, "score");
    if (failed) {
      const err = await parseApiError(failed);
      showToast("error", t("download.failed"), err.detail || err.error);
    }
  } catch (e) {
    showToast("error", t("download.failed"), e instanceof Error ? e.message : String(e));
  }
}

// ── Track extraction (Part 8.1) ───────────────────────────────────────────────
const extractBtn      = document.getElementById("extract-btn")!;
const extractDialog   = document.getElementById("extract-dialog")!;
const extractFmtGp5   = document.getElementById("extract-fmt-gp5") as HTMLButtonElement;
const extractFmtGpx   = document.getElementById("extract-fmt-gpx") as HTMLButtonElement;
const extractInvert   = document.getElementById("extract-invert") as HTMLInputElement;
const extractSummary  = document.getElementById("extract-summary")!;
const extractDownload = document.getElementById("extract-download-btn") as HTMLButtonElement;
const extractClose    = document.getElementById("extract-close-btn") as HTMLButtonElement;

let extractFormat: "gp5" | "gpx" = "gp5";

function getSelectedTrackIndices(): number[] {
  return Array.from(
    trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]:checked")
  ).map((cb) => parseInt(cb.dataset.index ?? "0"));
}

function updateExtractSummary(): void {
  const selected = getSelectedTrackIndices();
  const total = trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").length;
  const invert = extractInvert.checked;
  const kept = invert ? total - selected.length : selected.length;
  const keptStr = kept === 1 ? "1 track" : `${kept} tracks`;
  if (total === 0) {
    extractSummary.textContent = "No score loaded";
    extractDownload.disabled = true;
    return;
  }
  if (kept === 0) {
    extractSummary.textContent = "No tracks would remain";
    extractDownload.disabled = true;
    return;
  }
  extractSummary.textContent = `${keptStr} of ${total} will be exported`;
  extractDownload.disabled = false;
}

function openExtractDialog(): void {
  if (!currentScoreId) return;
  updateExtractSummary();
  extractDialog.classList.add("visible");
}

function closeExtractDialog(): void {
  extractDialog.classList.remove("visible");
}

async function runExtract(): Promise<void> {
  if (!currentScoreId) return;
  const selected = getSelectedTrackIndices();
  const invert = extractInvert.checked;
  const format = extractFormat;

  if (!invert && selected.length === 0) {
    extractSummary.textContent = "Select at least one track";
    return;
  }

  extractDownload.disabled = true;
  extractDownload.textContent = "Downloading…";

  try {
    const res = await fetch(`/api/score/${currentScoreId}/extract`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tracks: selected, invert, format, lyrics_from: exportLyricsFrom("extract-lyrics-from") }),
    });

    if (!res.ok) {
      const err = await parseApiError(res);
      extractSummary.textContent = `Error: ${err.error}`;
      showToast("error", `Extract failed: ${err.error}`, err.detail);
      return;
    }

    const blob = await res.blob();
    const fileName = fileNameFromDisposition(res.headers.get("Content-Disposition"), `extracted.${format}`);
    await saveBlob(blob, fileName);

    showToast("success", "Extract complete", fileName);
    showLyricsNotice(res);
    closeExtractDialog();
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    extractSummary.textContent = `Error: ${msg}`;
    showToast("error", "Extract failed", msg);
  } finally {
    extractDownload.disabled = false;
    extractDownload.textContent = "Download";
  }
}

extractBtn.addEventListener("click", openExtractDialog);
extractClose.addEventListener("click", closeExtractDialog);
extractDownload.addEventListener("click", () => void runExtract());

extractInvert.addEventListener("change", updateExtractSummary);

extractFmtGp5.addEventListener("click", () => {
  extractFormat = "gp5";
  extractFmtGp5.classList.add("active");
  extractFmtGpx.classList.remove("active");
});

extractFmtGpx.addEventListener("click", () => {
  extractFormat = "gpx";
  extractFmtGpx.classList.add("active");
  extractFmtGp5.classList.remove("active");
});

// ── Settings modal (Part 9.2) ────────────────────────────────────────────────
const settingsBtn      = document.getElementById("settings-btn") as HTMLButtonElement;
const settingsModal    = document.getElementById("settings-modal")!;
const settingsClose    = document.getElementById("settings-close") as HTMLButtonElement;
const settingsUiTheme    = document.getElementById("settings-ui-theme") as HTMLSelectElement;
const settingsScoreTheme = document.getElementById("settings-score-theme") as HTMLSelectElement;
const settingsScoreEngine = document.getElementById("settings-score-engine") as HTMLSelectElement;
const settingsMode     = document.getElementById("settings-mode") as HTMLSelectElement;
const settingsLayout   = document.getElementById("settings-layout") as HTMLSelectElement;
const settingsZoom     = document.getElementById("settings-zoom") as HTMLInputElement;
const settingsZoomVal  = document.getElementById("settings-zoom-val")!;
const settingsSoundfont = document.getElementById("settings-soundfont") as HTMLInputElement;
const settingsSoundfontCurrent = document.getElementById("settings-soundfont-current")!;
const settingsSave     = document.getElementById("settings-save") as HTMLButtonElement;
const settingsReset    = document.getElementById("settings-reset") as HTMLButtonElement;
const settingsGameColors = document.getElementById("settings-game-colors") as HTMLSelectElement;
const settingsHidePercussion = document.getElementById("settings-hide-percussion") as HTMLInputElement;
const settingsStyleThreshold = document.getElementById("settings-style-threshold") as HTMLInputElement;
settingsStyleThreshold.min = String(MIN_STYLE_THRESHOLD_PCT);
settingsStyleThreshold.max = String(MAX_STYLE_THRESHOLD_PCT);
const settingsFingerColors = [1, 2, 3, 4].map(
  (finger) => document.getElementById(`settings-finger-color-${finger}`) as HTMLInputElement,
);
const settingsScaleDiagrams = document.getElementById("settings-scale-diagrams") as HTMLSelectElement;
const settingsScaleOutside = document.getElementById("settings-scale-outside") as HTMLInputElement;
const settingsScaleOutsideColor = document.getElementById("settings-scale-outside-color") as HTMLInputElement;
document.getElementById("settings-finger-colors-default")!.addEventListener("click", () => {
  settingsFingerColors.forEach((input, index) => { input.value = DEFAULT_FINGER_COLORS[index]; });
});
const settingsAsciiWidth = document.getElementById("settings-ascii-width") as HTMLInputElement;
settingsAsciiWidth.min = String(MIN_ASCII_TAB_WIDTH);
settingsAsciiWidth.max = String(MAX_ASCII_TAB_WIDTH);
const settingsChordFields: ChordSettingsFields = {
  groups: document.getElementById("settings-chord-groups")!,
  exceptions: document.getElementById("settings-chord-exceptions")!,
  add: document.getElementById("settings-chord-add") as HTMLButtonElement,
};
initChordSettings(settingsChordFields);
const settingsLanguage = document.getElementById("settings-language") as HTMLSelectElement;
const settingsLanguageAuto = document.getElementById("settings-language-auto") as HTMLOptionElement;
settingsLanguageAuto.textContent = t("settings.language.auto", {
  language: LANG_NAMES[detectLang(systemLanguages())],
});
/** sessionStorage: a notice to show once the page has reloaded. */
const SESSION_LANGUAGE_NOTICE = "languageNotice";

/** Keep the language choice (server, else this browser); reload when the
 * UI language changes, since nothing is re-rendered live. */
async function applyLanguagePref(pref: LangPref): Promise<void> {
  const storage = browserStorage();
  if (pref === readLangMirror(storage)) return;
  const outcome = await saveLanguage(pref, storage);
  const reload = resolveLang(pref, systemLanguages()) !== lang();
  if (outcome === "browser-only") {
    if (!reload) {
      showToast("info", t("settings.language.browserOnly"));
    } else {
      try { sessionStorage.setItem(SESSION_LANGUAGE_NOTICE, "browser-only"); } catch { /* no notice */ }
    }
  }
  if (reload) location.reload();
}

function showPendingLanguageNotice(): void {
  try {
    if (sessionStorage.getItem(SESSION_LANGUAGE_NOTICE) === null) return;
    sessionStorage.removeItem(SESSION_LANGUAGE_NOTICE);
  } catch {
    return;
  }
  showToast("info", t("settings.language.browserOnly"));
}
showPendingLanguageNotice();

// Settings › Keyboard: the shortcut list, a draft until Save.
const keymapView = initKeymapView({
  container: document.getElementById("settings-panel-keys")!,
  toast: (kind, title, detail) => showToast(kind, title, detail),
});

/** The dialog's settings as kept now. */
function storedSettings(): DialogSettings {
  const mode   = localStorage.getItem(PREF_MODE)   ?? DEFAULT_MODE;
  const layout = localStorage.getItem(PREF_LAYOUT) ?? DEFAULT_LAYOUT;
  const scale  = parseFloat(localStorage.getItem(PREF_SCALE) ?? DEFAULT_SCALE);
  return {
    language: readLangMirror(browserStorage()),
    uiTheme: parseUiTheme(readPref(PREF_UI_THEME)),
    scoreTheme: parseScoreTheme(readPref(PREF_SCORE_THEME)),
    scoreEngine: savedEngine(),
    notation: mode in staveProfileMap ? mode : DEFAULT_MODE,
    layout: layout in layoutModeMap ? layout : DEFAULT_LAYOUT,
    zoom: Math.round((isNaN(scale) ? 1 : scale) * 100),
    gameColors: gameColoring,
    fingerColors: FINGER_COLORS.slice(1),
    scaleDiagrams: scaleStyle().diagrams,
    scaleOutside: scaleStyle().outside,
    scaleOutsideColor: scaleStyle().outsideColor,
    styleIconsFrom: styleThreshold(),
    asciiTabWidth: asciiTabWidth(),
    hidePercussionOnOpen: loadFlag(browserStorage(), PREF_HIDE_PERCUSSION, false),
    chords: chordRules,
    soundFont: localStorage.getItem(PREF_SOUNDFONT) ?? "",
    renamePattern: allowEdit ? savedRenamePattern : null,
    keys: keymap,
  };
}

/** What Reset gives. */
function defaultSettings(): DialogSettings {
  return {
    language: "auto",
    uiTheme: parseUiTheme(null),
    scoreTheme: parseScoreTheme(null),
    scoreEngine: parseScoreEngine(null),
    notation: DEFAULT_MODE,
    layout: DEFAULT_LAYOUT,
    zoom: Math.round(parseFloat(DEFAULT_SCALE) * 100),
    gameColors: parseNoteColoring(null),
    fingerColors: [...DEFAULT_FINGER_COLORS],
    scaleDiagrams: parseScaleDiagrams(null),
    scaleOutside: false,
    scaleOutsideColor: DEFAULT_OUTSIDE_COLOR,
    styleIconsFrom: DEFAULT_STYLE_THRESHOLD_PCT,
    asciiTabWidth: DEFAULT_ASCII_TAB_WIDTH,
    hidePercussionOnOpen: false,
    chords: defaultChordRules(),
    soundFont: "",
    renamePattern: allowEdit ? "" : null,
    keys: DEFAULT_KEYMAP,
  };
}

/** What each setting may be: the dialog's own options and ranges. */
function settingsChoices(): SettingsChoices {
  const options = (select: HTMLSelectElement) => [...select.options].map((option) => option.value);
  return {
    language: options(settingsLanguage),
    uiTheme: options(settingsUiTheme),
    scoreTheme: options(settingsScoreTheme),
    scoreEngine: options(settingsScoreEngine),
    notation: options(settingsMode),
    layout: options(settingsLayout),
    gameColors: options(settingsGameColors),
    zoom: { min: Number(settingsZoom.min), max: Number(settingsZoom.max), step: Number(settingsZoom.step) },
    styleIconsFrom: { min: MIN_STYLE_THRESHOLD_PCT, max: MAX_STYLE_THRESHOLD_PCT },
    asciiTabWidth: { min: MIN_ASCII_TAB_WIDTH, max: MAX_ASCII_TAB_WIDTH },
  };
}

/** Show `values` in the dialog's fields (kept on Save). */
function fillSettingsForm(values: DialogSettings): void {
  settingsLanguage.value   = values.language;
  settingsUiTheme.value    = values.uiTheme;
  settingsScoreTheme.value = values.scoreTheme;
  settingsScoreEngine.value = values.scoreEngine;
  settingsMode.value       = values.notation;
  settingsLayout.value     = values.layout;
  settingsZoom.value       = String(values.zoom);
  settingsZoomVal.textContent = `${values.zoom}%`;
  settingsSoundfont.value  = values.soundFont;
  settingsGameColors.value = values.gameColors;
  settingsFingerColors.forEach((input, index) => { input.value = values.fingerColors[index]; });
  settingsScaleDiagrams.value = values.scaleDiagrams;
  settingsScaleOutside.checked = values.scaleOutside;
  settingsScaleOutsideColor.value = values.scaleOutsideColor;
  settingsStyleThreshold.value = String(values.styleIconsFrom);
  settingsAsciiWidth.value = String(values.asciiTabWidth);
  settingsHidePercussion.checked = values.hidePercussionOnOpen;
  showChordRules(settingsChordFields, values.chords);
  if (values.renamePattern !== null) settingsRenamePattern.value = values.renamePattern;
  keymapView.show(values.keys);
}

/** What the dialog's fields show, saved or not. */
function readSettingsForm(): DialogSettings {
  const zoom = parseInt(settingsZoom.value, 10);
  return {
    language: settingsLanguage.value,
    uiTheme: settingsUiTheme.value,
    scoreTheme: settingsScoreTheme.value,
    scoreEngine: settingsScoreEngine.value,
    notation: settingsMode.value,
    layout: settingsLayout.value,
    zoom: isNaN(zoom) ? 100 : zoom,
    gameColors: settingsGameColors.value,
    fingerColors: settingsFingerColors.map((input) => input.value),
    scaleDiagrams: settingsScaleDiagrams.value,
    scaleOutside: settingsScaleOutside.checked,
    scaleOutsideColor: settingsScaleOutsideColor.value,
    styleIconsFrom: clampStyleThreshold(settingsStyleThreshold.value),
    asciiTabWidth: clampAsciiTabWidth(settingsAsciiWidth.value),
    hidePercussionOnOpen: settingsHidePercussion.checked,
    chords: readChordRules(settingsChordFields),
    soundFont: settingsSoundfont.value.trim(),
    renamePattern: allowEdit ? settingsRenamePattern.value.trim() : null,
    keys: keymapView.value(),
  };
}

function loadSettingsFromStorage(): void {
  fillSettingsForm(storedSettings());
  settingsSoundfontCurrent.textContent = currentSoundFont
    ? `In use: ${currentSoundFont.label}${soundFontReady ? "" : " (not loaded yet)"}`
    : "";
}

/** Re-resolve and reload the SoundFont after the override changed. */
function reloadSoundFontIfChanged(previousOverride: string | null): void {
  if ((localStorage.getItem(PREF_SOUNDFONT) ?? null) === previousOverride) return;
  void resolveSoundFont().then(applySoundFont);
}

const settingsNav = document.getElementById("settings-nav")!;
const settingsTabs = settingsNav.querySelectorAll<HTMLButtonElement>("[role=tab]");
const settingsPanels = settingsModal.querySelectorAll<HTMLElement>(".settings-panel");

/** Show one section of Settings and remember it for the next opening.
 * Fields keep what was typed in the others until Save or close. */
function showSettingsSection(section: SettingsSection): void {
  for (const tab of settingsTabs) {
    const selected = tab.dataset.section === section;
    tab.setAttribute("aria-selected", String(selected));
    tab.classList.toggle("active", selected);
    tab.tabIndex = selected ? 0 : -1;
  }
  for (const panel of settingsPanels) panel.hidden = panel.dataset.section !== section;
  writePref(PREF_SETTINGS_SECTION, section);
}

settingsNav.addEventListener("click", (event) => {
  const tab = (event.target as HTMLElement).closest<HTMLButtonElement>("[role=tab]");
  if (tab) showSettingsSection(parseSettingsSection(tab.dataset.section));
});

settingsNav.addEventListener("keydown", (event) => {
  const current = parseSettingsSection((document.activeElement as HTMLElement | null)?.dataset.section);
  const next = sectionForKey(current, event.key);
  if (next === null) return;
  event.preventDefault();
  showSettingsSection(next);
  settingsNav.querySelector<HTMLButtonElement>(`[data-section="${next}"]`)?.focus();
});

/** Open Settings on `section`, else on the one shown last. */
function openSettings(section?: SettingsSection): void {
  loadSettingsFromStorage();
  showSettingsSection(section ?? parseSettingsSection(readPref(PREF_SETTINGS_SECTION)));
  settingsModal.classList.add("visible");
  void refreshIndexStatus();
  void refreshMusicBrainzStatus();
  void loadRenamePattern();
}

const musicBrainzStatusText = document.getElementById("musicbrainz-status")!;
const musicBrainzCrawlerText = document.getElementById("musicbrainz-crawler")!;
const musicBrainzStart = document.getElementById("musicbrainz-start") as HTMLButtonElement;
const musicBrainzStop = document.getElementById("musicbrainz-stop") as HTMLButtonElement;
const musicBrainzImportText = document.getElementById("musicbrainz-import")!;
const musicBrainzImportBtn = document.getElementById("musicbrainz-import-btn") as HTMLButtonElement;
const MUSICBRAINZ_POLL_MS = 2000;
let musicBrainzPoll: ReturnType<typeof setTimeout> | null = null;

/** Settings › MusicBrainz metadata: what the server's database holds and
 * what the crawler does, refreshed while it works and Settings is open. */
async function refreshMusicBrainzStatus(): Promise<void> {
  let status: MusicBrainzStatus | null = null;
  try {
    const res = await fetch("/api/musicbrainz/status");
    if (!res.ok) {
      const err = await parseApiError(res);
      musicBrainzStatusText.textContent = `Unavailable: ${err.error}`;
    } else {
      status = await res.json() as MusicBrainzStatus;
    }
  } catch {
    musicBrainzStatusText.textContent = "Unavailable";
  }
  musicBrainzStart.disabled = !status?.enabled;
  musicBrainzStop.disabled = !status?.enabled || status.crawler.library_queued === 0;
  musicBrainzCrawlerText.textContent = status ? formatCrawler(status) : "";
  const newer = status ? newerDump(status) : null;
  const importLine = status ? formatImport(status) : "";
  musicBrainzImportText.textContent = [importLine, newer ? `A newer dump is out: ${newer}` : ""].filter(Boolean).join(" — ");
  musicBrainzImportBtn.disabled = !status?.enabled || status.import.running;
  if (status) musicBrainzStatusText.textContent = formatMusicBrainzStatus(status);
  if (status) showReviewCount(status.enabled ? status.unsure : 0);
  if (status && crawlerActive(status) && settingsModal.classList.contains("visible") && musicBrainzPoll === null) {
    musicBrainzPoll = setTimeout(() => {
      musicBrainzPoll = null;
      void refreshMusicBrainzStatus();
    }, MUSICBRAINZ_POLL_MS);
  }
}

async function crawlLibrary(action: "start" | "stop"): Promise<void> {
  try {
    const res = await fetch("/api/musicbrainz/crawl", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ action }),
    });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", err.error, err.detail);
      return;
    }
    const { files } = await res.json() as { files: number };
    showToast(
      "info",
      action === "start" ? `${formatCount(files)} scores to look up` : `Stopped (${formatCount(files)} scores left out)`,
    );
  } catch (e) {
    showToast("error", "MusicBrainz", e instanceof Error ? e.message : String(e));
  }
  await refreshMusicBrainzStatus();
}

async function importDump(): Promise<void> {
  const sure = confirm(
    "Import MusicBrainz's newest dump?\n\nIt streams about 27 GB from data.metabrainz.org (nothing is saved but what this library needs) and takes an hour or more. The server stays usable meanwhile.",
  );
  if (!sure) return;
  try {
    const res = await fetch("/api/musicbrainz/import", { method: "POST" });
    if (!res.ok) {
      const err = await parseApiError(res);
      showToast("error", err.error, err.detail);
      return;
    }
    showToast("info", "MusicBrainz dump import started");
  } catch (e) {
    showToast("error", "MusicBrainz", e instanceof Error ? e.message : String(e));
  }
  await refreshMusicBrainzStatus();
}

musicBrainzImportBtn.addEventListener("click", () => void importDump());
musicBrainzStart.addEventListener("click", () => void crawlLibrary("start"));
musicBrainzStop.addEventListener("click", () => void crawlLibrary("stop"));

function closeSettings(): void {
  keymapView.cancel();
  settingsModal.classList.remove("visible");
}

// ── Library index controls (Part 10.3) ───────────────────────────────────────
const indexStatusText = document.getElementById("index-status")!;
const indexReindexBtn = document.getElementById("index-reindex") as HTMLButtonElement;
const indexRebuildBtn = document.getElementById("index-rebuild") as HTMLButtonElement;
const INDEX_POLL_MS = 1000;
/** A run this page started and is following over SSE. */
let indexStreaming = false;
let indexPoll: ReturnType<typeof setTimeout> | null = null;

function setIndexButtonsEnabled(enabled: boolean): void {
  indexReindexBtn.disabled = !enabled;
  indexRebuildBtn.disabled = !enabled;
}

function showIndexStatus(status: IndexStatus | null): void {
  if (!status) {
    indexStatusText.textContent = "Index status unavailable";
    setIndexButtonsEnabled(false);
    return;
  }
  const watching = status.enabled && !status.running && status.watching === true;
  const parts = [formatIndexStatus(status)];
  if (watching) parts.push(t("index.watching"));
  const pending = status.effort_pending ?? 0;
  if (status.enabled && !status.running && pending > 0) {
    parts.push(t("index.effortPending", { count: formatCount(pending) }));
  }
  indexStatusText.textContent = parts.join(" · ");
  setIndexButtonsEnabled(status.enabled && !status.running && !indexStreaming);
}

/** Fetch and show the status; while another run goes on (e.g. from another
 * tab), keep polling as long as Settings is open. */
async function refreshIndexStatus(): Promise<void> {
  const status = await fetchIndexStatus();
  if (status) indexStatus = status;
  if (indexStreaming) return;
  showIndexStatus(status);
  if (status?.running && settingsModal.classList.contains("visible") && indexPoll === null) {
    indexPoll = setTimeout(() => {
      indexPoll = null;
      void refreshIndexStatus();
    }, INDEX_POLL_MS);
  }
}

function handleIndexEvent(event: IndexEvent): void {
  if (event.type === "progress") {
    const name = baseName(event.file);
    indexStatusText.textContent = `Indexing ${formatCount(event.current)}/${formatCount(event.total)}: ${name}`;
  } else if (event.type === "done") {
    showToast("success", "Library indexed", runSummary(event));
    if (!addedPanel.hidden) void loadAdded();
  } else if (event.type === "error") {
    showToast("error", "Indexing failed", event.message);
  }
}

/** Start an index run (`full`: parse every file again) and follow it. */
async function startIndexRun(full: boolean): Promise<void> {
  indexStreaming = true;
  setIndexButtonsEnabled(false);
  indexStatusText.textContent = "Starting…";
  try {
    const failed = await postEventStream("/api/index/rebuild", { full }, (message) =>
      handleIndexEvent(message as IndexEvent),
    );
    if (failed?.status === 409) {
      showToast("info", "An index run is already in progress");
    } else if (failed) {
      const err = await parseApiError(failed);
      showToast("error", `Indexing failed: ${err.error}`, err.detail);
    }
  } catch (e) {
    showToast("error", "Indexing failed", e instanceof Error ? e.message : String(e));
  } finally {
    indexStreaming = false;
    void refreshTags();
    void refreshBands();
    await refreshIndexStatus();
    // New facets and counts for the Files dialog.
    if (!librarySearch.hidden) {
      await loadFacets();
      if (!isSearchActive(readSearchState())) searchInfo.textContent = searchIdleHint();
    }
  }
}

indexReindexBtn.addEventListener("click", () => void startIndexRun(false));
indexRebuildBtn.addEventListener("click", () => void startIndexRun(true));

/** Show the UI in `theme` (the colors: styles/theme.css). */
function applyUiTheme(theme: UiTheme): void {
  document.documentElement.dataset.theme = theme;
  // The timeline's canvas takes its colors from the theme.
  timelineView.refresh();
}

/** Push the score's theme into alphaTab and its page. The caller updates
 * alphaTab's settings and renders. */
function applyScoreTheme(theme: ScoreTheme): void {
  api.settings.fillFromJson({ display: { resources: { ...SCORE_THEMES[theme].colors } } });
  showScorePage(theme);
}

/** The page behind the score, the playback cursor's colors, and how the
 * score's colors print. */
function showScorePage(theme: ScoreTheme): void {
  const { background, cursor, barTint, colors } = SCORE_THEMES[theme];
  const root = document.documentElement.style;
  root.setProperty("--score-page", background);
  root.setProperty("--score-cursor", cursor);
  root.setProperty("--score-bar-tint", barTint);
  // Our renderer's drawing takes its colors from the page.
  root.setProperty("--score-ink", colors.mainGlyphColor);
  root.setProperty("--score-lines", colors.staffLineColor);
  let printStyle = document.getElementById("score-print-colors");
  if (!printStyle) {
    printStyle = document.createElement("style");
    printStyle.id = "score-print-colors";
    document.head.appendChild(printStyle);
  }
  printStyle.textContent = printColorRules(theme);
}

/** Apply a saved rendering mode: toggle toolbar button + push into alphaTab. */
function applyRenderingMode(mode: string): void {
  document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((btn) =>
    btn.classList.toggle("active", btn.dataset.mode === mode)
  );
  api.settings.display.staveProfile = profileFor(mode);
}

/** Apply a saved layout mode: toggle toolbar button + push into alphaTab. */
function applyLayoutMode(layout: string): void {
  document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((btn) =>
    btn.classList.toggle("active", btn.dataset.layout === layout)
  );
  api.settings.display.layoutMode =
    layoutModeMap[layout] ?? alphaTab.LayoutMode.Page;
}

/** Apply a saved zoom scale: sync slider readout + push into alphaTab. */
function applyZoomScale(scale: number): void {
  const pct = Math.round(scale * 100);
  zoomSlider.value = String(pct);
  zoomValue.textContent = `${pct}%`;
  api.settings.display.scale = scale;
}

/** Save: the rename pattern first (the server checks it; a refused one
 * keeps Settings open), then the rest. */
async function saveSettings(): Promise<void> {
  if (!(await saveRenamePattern())) {
    // The error is under Library, maybe not the section shown.
    showSettingsSection("library");
    settingsRenamePattern.focus();
    return;
  }
  applySettings();
}

function applySettings(): void {
  const mode    = settingsMode.value;
  const layout  = settingsLayout.value;
  const zoomPct = parseInt(settingsZoom.value, 10);
  const scale   = (isNaN(zoomPct) ? 100 : zoomPct) / 100;
  const soundfont = settingsSoundfont.value.trim();
  const previousSoundfont = localStorage.getItem(PREF_SOUNDFONT);

  localStorage.setItem(PREF_MODE, mode);
  localStorage.setItem(PREF_LAYOUT, layout);
  localStorage.setItem(PREF_SCALE, String(scale));
  if (soundfont) {
    localStorage.setItem(PREF_SOUNDFONT, soundfont);
  } else {
    localStorage.removeItem(PREF_SOUNDFONT);
  }

  const uiTheme = parseUiTheme(settingsUiTheme.value);
  const scoreTheme = parseScoreTheme(settingsScoreTheme.value);
  writePref(PREF_UI_THEME, uiTheme);
  writePref(PREF_SCORE_THEME, scoreTheme);
  writePref(PREF_SCORE_ENGINE, parseScoreEngine(settingsScoreEngine.value));

  setGameColoring(parseNoteColoring(settingsGameColors.value));
  changeFingerColors(settingsFingerColors.map((input) => input.value));
  // Drawn by the render below.
  writePref(PREF_SCALE_DIAGRAMS, parseScaleDiagrams(settingsScaleDiagrams.value));
  writePref(PREF_SCALE_OUTSIDE, settingsScaleOutside.checked ? "on" : "off");
  writePref(PREF_SCALE_OUTSIDE_COLOR, settingsScaleOutsideColor.value);
  localStorage.setItem(PREF_STYLE_THRESHOLD, String(clampStyleThreshold(settingsStyleThreshold.value)));
  localStorage.setItem(PREF_ASCII_TAB_WIDTH, String(clampAsciiTabWidth(settingsAsciiWidth.value)));
  // Applies to the next fresh open, not to the scores open now.
  saveFlag(browserStorage(), PREF_HIDE_PERCUSSION, settingsHidePercussion.checked);
  // Drawn by the render below.
  setChordRules(readChordRules(settingsChordFields));
  // The Files lists are fetched again when opened; the sidebar is redrawn now.
  decorateTrackList();
  setKeymap(keymapView.value());

  applyUiTheme(uiTheme);
  applyScoreTheme(scoreTheme);
  applyRenderingMode(mode);
  applyLayoutMode(layout);
  applyZoomScale(scale);
  api.updateSettings();
  if (!applyScoreEngine()) api.render();
  reloadSoundFontIfChanged(previousSoundfont);

  showToast("success", "Settings saved");
  closeSettings();
  void applyLanguagePref(parseLangPref(settingsLanguage.value));
}

/** Use `next` as the shortcuts and keep it (none stored: the defaults). */
function setKeymap(next: Keymap): void {
  keymap = next;
  try {
    if (next === DEFAULT_KEYMAP) browserStorage()?.removeItem(PREF_KEYMAP);
    else browserStorage()?.setItem(PREF_KEYMAP, JSON.stringify(keymapToJson(next)));
  } catch {
    // Kept for this page only.
  }
  refreshShortcutTitles();
  refreshEditAffordance();
  updateTransportButtons();
}

function resetSettings(): void {
  const previousSoundfont = localStorage.getItem(PREF_SOUNDFONT);
  localStorage.removeItem(PREF_MODE);
  localStorage.removeItem(PREF_LAYOUT);
  localStorage.removeItem(PREF_SCALE);
  localStorage.removeItem(PREF_SOUNDFONT);
  localStorage.removeItem(PREF_UI_THEME);
  localStorage.removeItem(PREF_SCORE_THEME);
  localStorage.removeItem(PREF_SCORE_ENGINE);
  localStorage.removeItem(PREF_GAME_COLORS);
  localStorage.removeItem(PREF_STYLE_THRESHOLD);
  localStorage.removeItem(PREF_ASCII_TAB_WIDTH);
  localStorage.removeItem(PREF_HIDE_PERCUSSION);
  setChordRules(defaultChordRules());
  localStorage.removeItem(PREF_CHORD_RULES);
  setKeymap(DEFAULT_KEYMAP);
  decorateTrackList();
  gameColoring = parseNoteColoring(null);
  requestGameFrame();
  loadSettingsFromStorage();

  applyUiTheme(parseUiTheme(null));
  applyScoreTheme(parseScoreTheme(null));
  applyRenderingMode(DEFAULT_MODE);
  applyLayoutMode(DEFAULT_LAYOUT);
  applyZoomScale(parseFloat(DEFAULT_SCALE));
  api.updateSettings();
  if (!applyScoreEngine()) api.render();
  reloadSoundFontIfChanged(previousSoundfont);

  showToast("info", "Settings reset to defaults");
  void applyLanguagePref("auto");
}

settingsBtn.addEventListener("click", () => openSettings());
settingsClose.addEventListener("click", closeSettings);
settingsSave.addEventListener("click", () => void saveSettings());
settingsReset.addEventListener("click", resetSettings);

// ── Settings › Export / Import (settingsFile.ts) ──────────────────────────────
// Export saves what the fields show (saved or not); Import fills the fields,
// kept on Save like typed values. Missing or no longer valid settings get
// their default, and the toast says which.
const settingsExport = document.getElementById("settings-export") as HTMLButtonElement;
const settingsImport = document.getElementById("settings-import") as HTMLButtonElement;
const settingsImportFile = document.getElementById("settings-import-file") as HTMLInputElement;

settingsExport.addEventListener("click", () => {
  const blob = new Blob([exportSettings(readSettingsForm())], { type: "application/json" });
  saveBlob(blob, "guitar-io-settings.json").catch((e: unknown) =>
    showToast("error", t("download.failed"), e instanceof Error ? e.message : String(e)),
  );
});

settingsImport.addEventListener("click", () => settingsImportFile.click());

settingsImportFile.addEventListener("change", async () => {
  const file = settingsImportFile.files?.[0];
  settingsImportFile.value = "";
  if (!file) return;
  let text: string;
  try {
    text = await file.text();
  } catch (e) {
    showToast("error", t("settings.import.failed"), e instanceof Error ? e.message : String(e));
    return;
  }
  const result = importSettings(text, defaultSettings(), settingsChoices());
  if (!result.ok) {
    showToast("error", t("settings.import.failed"), t(result.error === "json" ? "settings.import.notJson" : "settings.import.notSettings"));
    return;
  }
  const { settings, defaulted, ignored } = result.imported;
  fillSettingsForm(settings);
  const details = [
    defaulted.length > 0 ? t("settings.import.defaulted", { names: listForToast(defaulted) }) : "",
    ignored.length > 0 ? t("settings.import.ignored", { names: listForToast(ignored) }) : "",
  ].filter((line) => line !== "").join(" · ");
  // Long enough to read the names.
  showToast(details === "" ? "success" : "info", t("settings.import.done"), details || undefined, details === "" ? undefined : 12000);
});

settingsZoom.addEventListener("input", () => {
  settingsZoomVal.textContent = `${settingsZoom.value}%`;
});

// Click outside modal closes it
settingsModal.addEventListener("mousedown", (e) => {
  if (e.target === settingsModal) closeSettings();
});

// ── Tabs: Library, Favorites, one per open score ─────────────────────────────
// Only the active score tab is loaded in alphaTab. Leaving a score tab
// snapshots what it shows (tracks, loop, position, view); coming back loads
// its session again (reopened by path if the server dropped it) and puts
// the snapshot back. Disk tabs survive a reload (`tabs.ts`).
const transportBar = document.getElementById("transport-bar")!;
const libraryPage = document.getElementById("library-page")!;
const favoritesPage = document.getElementById("favorites-page")!;

let tabs: TabsState = loadSavedTabs();
/** The tab being loaded: what to restore once its score is in. */
let pendingRestore: ScoreTab | null = null;
/** Its loop and position wait for the render and the MIDI timing. */
let restoreToLoop: ScoreTab | null = null;

function loadSavedTabs(): TabsState {
  try {
    return fromSaved(JSON.parse(browserStorage()?.getItem(PREF_OPEN_TABS) ?? "null"));
  } catch {
    return EMPTY_TABS;
  }
}

function persistTabs(): void {
  try {
    browserStorage()?.setItem(PREF_OPEN_TABS, JSON.stringify(toSaved(tabs)));
  } catch {
    // Remembering tabs is a convenience.
  }
}

function renderTabs(): void {
  renderTabStrip(tabs, {
    activate: (tab) => void switchTo(tab),
    close: (key) => void requestCloseScoreTab(key),
  });
  showPage(tabs.active);
  // Playback stays reachable from every tab while a score is loaded.
  transportBar.hidden = currentScoreId === null;
}

/** How the score shows now: the active tab's view. */
function currentView(): ViewState {
  const mode = document.querySelector<HTMLButtonElement>(".mode-btn.active")?.dataset.mode ?? DEFAULT_MODE;
  const layout = document.querySelector<HTMLButtonElement>(".layout-btn.active")?.dataset.layout ?? DEFAULT_LAYOUT;
  return {
    mode,
    layout,
    zoomPct: currentZoomPct(),
    instrument: instrumentPref,
    transpose: transposeSemitones,
    chords: chordPicks,
    bass: bassRemovals,
    timeline: timelineOpen,
    mixer: mixerOpen,
    bottomTab,
  };
}

/** Put a tab's view back, before its score loads (the load renders it). */
function applyView(view: ViewState): void {
  document.querySelectorAll<HTMLButtonElement>(".mode-btn").forEach((button) =>
    button.classList.toggle("active", button.dataset.mode === view.mode)
  );
  document.querySelectorAll<HTMLButtonElement>(".layout-btn").forEach((button) =>
    button.classList.toggle("active", button.dataset.layout === view.layout)
  );
  api.settings.display.staveProfile = profileFor(view.mode);
  api.settings.display.layoutMode = layoutModeMap[view.layout] ?? alphaTab.LayoutMode.Page;
  const zoom = Math.max(ZOOM_MIN, Math.min(ZOOM_MAX, Math.round(view.zoomPct)));
  zoomSlider.value = String(zoom);
  zoomValue.textContent = `${zoom}%`;
  api.settings.display.scale = zoom / 100;
  api.updateSettings();
  timelineOpen = view.timeline;
  reflectToggle(timelineBtn, timelineOpen);
  mixerOpen = view.mixer;
  reflectToggle(mixerBtn, mixerOpen);
  setInstrumentPref(parseInstrumentPref(view.instrument));
  // After the instrument (asking for it picks its tab): the tab's own.
  bottomTab = view.bottomTab;
  refreshInstrument();
  // Put on the model once it's loaded (the `scoreLoaded` handler above).
  transposeSemitones = clampTranspose(view.transpose);
  chordPicks = view.chords;
  bassRemovals = view.bass;
}

/** What the active score tab shows now, to put back when it's shown again;
 * `null` when it isn't the loaded score. */
function snapshotOf(tab: ScoreTab | null): Partial<ScoreTab> | null {
  if (!tab || !scoreReady || tab.sessionId !== currentScoreId) return null;
  return {
    view: currentView(),
    tracks: editor.state()?.tracks ?? api.tracks.map((track) => track.index),
    edit: editor.state(),
    loop: loopBars ? { ...loopBars, looping: api.isLooping } : null,
    position: {
      tick: api.tickPosition,
      scrollTop: scoreContainer.scrollTop,
      scrollLeft: scoreContainer.scrollLeft,
    },
  };
}

/** Show a tab. `next` may be a state with the tab just added. */
async function switchTo(active: ActiveTab, next: TabsState = tabs): Promise<void> {
  closeChordPopover();
  closePopover();
  const leaving = activeScoreTab(tabs);
  const snapshot = snapshotOf(leaving);
  tabs = next;
  if (leaving && snapshot) tabs = updateTab(tabs, leaving.key, snapshot);
  tabs = activate(tabs, active);
  persistTabs();
  renderTabs();
  closeMenus();
  // The library search follows the page shown (refreshed just below).
  placeSearch(false, false);

  if (active.kind === "gear") {
    void gearPage.refresh();
    void presetPage.refresh();
    void setupFilesPage.refresh();
    return;
  }
  if (active.kind !== "score") {
    refreshLibrary();
    return;
  }
  const tab = findTab(tabs, active.key);
  // Already the loaded score (back from Library): it kept its state.
  if (!tab || (tab.sessionId !== null && tab.sessionId === currentScoreId)) return;
  await loadTab(tab);
}

/** Whether the server still has the session (it drops idle ones). */
async function sessionAlive(id: string): Promise<boolean> {
  try {
    return (await fetch(`/api/score/${id}/info`)).ok;
  } catch {
    return false;
  }
}

async function loadTab(tab: ScoreTab): Promise<void> {
  let sessionId = tab.sessionId;
  if (sessionId !== null && !(await sessionAlive(sessionId))) sessionId = null;
  if (sessionId === null) {
    if (!tab.path) {
      showToast("error", "This upload is gone", "The server forgot it after an hour idle: open the file again");
      closeScoreTab(tab.key);
      return;
    }
    const session = await openPathSession(tab.path);
    if (!session) return;
    sessionId = session.id;
    tabs = updateTab(tabs, tab.key, { sessionId });
    persistTabs();
  }
  // Another tab may have been picked while this one was reopening.
  if (!isActive(tabs, { kind: "score", key: tab.key })) return;
  // A tab without a view yet (a fresh open) shows the score as written.
  if (tab.view) applyView(tab.view);
  else {
    transposeSemitones = 0;
    chordPicks = [];
    bassRemovals = [];
  }
  // A lick being opened decides the tracks and the loop itself.
  pendingRestore = pendingLick ? null : findTab(tabs, tab.key) ?? null;
  // A fresh open (no tracks remembered) shows the favorite track.
  favoriteTrackPending = !pendingLick && (findTab(tabs, tab.key)?.tracks ?? null) === null;
  loadScore(sessionId);
  renderTabs();
}

function closeScoreTab(key: string): void {
  const tab = findTab(tabs, key);
  if (!tab) return;
  editHistories.delete(key);
  const wasActive = isActive(tabs, { kind: "score", key });
  if (tab.sessionId !== null && tab.sessionId === currentScoreId) {
    // The viewer keeps the old drawing until another score loads, hidden.
    audioSource.reset();
    api.stop();
    currentScoreId = null;
    scoreReady = false;
    showMusicBrainz({ cover: null, notice: null, unsure: false, sections: [], correctable: false });
    updateTransportButtons();
  }
  tabs = closeTab(tabs, key);
  persistTabs();
  if (wasActive) void switchTo(tabs.active);
  else renderTabs();
}

/** The path of the loaded score is known (from `/info`): its tab gets it,
 * so it can be found again and restored. A restored tab of the same file
 * that wasn't opened yet gives way to this one. */
function onScorePathKnown(sessionId: string, path: string): void {
  const tab = findBySession(tabs, sessionId);
  if (!tab || tab.path === path) return;
  const twin = findByPath(tabs, path);
  if (twin && twin.key !== tab.key && twin.sessionId === null) tabs = closeTab(tabs, twin.key);
  tabs = updateTab(tabs, tab.key, { path });
  persistTabs();
  renderTabs();
}

/** Show `indices` (the sidebar's checkboxes follow). */
function showTracks(indices: number[]): void {
  const score = api.score;
  if (!score) return;
  const wanted = indices.filter((index) => index >= 0 && index < score.tracks.length);
  if (wanted.length === 0 || wanted.length === score.tracks.length) return;
  trackList.querySelectorAll<HTMLInputElement>("input[type=checkbox]").forEach((checkbox) => {
    checkbox.checked = wanted.includes(parseInt(checkbox.dataset.index ?? "-1", 10));
  });
  renderShownTracks(inOrder(wanted.map((index) => score.tracks[index]), trackOrder));
}

function sameTracks(left: number[], right: number[]): boolean {
  return left.length === right.length && left.every((index, position) => index === right[position]);
}

function tryRestoreTab(): void {
  const tab = restoreToLoop;
  if (!tab || tickCacheStale || !api.tickCache || !api.score || renderInProgress) return;
  const total = api.score.tracks.length;
  const wanted = (tab.tracks ?? []).filter((index) => index < total);
  if (wanted.length > 0 && wanted.length < total && !sameTracks(api.tracks.map((track) => track.index), wanted)) {
    return; // Its tracks are still being rendered.
  }
  restoreToLoop = null;
  if (tab.edit) editor.resume(tab.edit);
  const barCount = api.score.masterBars.length;
  if (tab.loop && tab.loop.lastBar < barCount) {
    applyLoopBars({ firstBar: tab.loop.firstBar, lastBar: tab.loop.lastBar });
    setLooping(tab.loop.looping);
  }
  if (tab.position) {
    (api as unknown as { tickPosition: number }).tickPosition = tab.position.tick;
    scoreContainer.scrollTop = tab.position.scrollTop;
    scoreContainer.scrollLeft = tab.position.scrollLeft;
  }
}

api.scoreLoaded.on((score) => {
  editor.reset();
  const loaded = currentScoreId ? findBySession(tabs, currentScoreId) : undefined;
  if (loaded && score.title.trim()) {
    tabs = updateTab(tabs, loaded.key, { title: score.title.trim() });
    persistTabs();
  } else if (loaded) {
    // No title in the file: the bar names it like its tab (the file name).
    scoreTitle.textContent = tabLabel(loaded);
    document.title = tabLabel(loaded);
  }
  renderTabs();
  const restore = pendingRestore;
  pendingRestore = null;
  if (!restore || restore.key !== loaded?.key) return;
  if (restore.tracks) showTracks(restore.tracks);
  restoreToLoop = restore;
  tryRestoreTab();
});
api.postRenderFinished.on(tryRestoreTab);
api.midiLoaded.on(tryRestoreTab);

// Leaving or reloading the page: remember what the active tab shows.
window.addEventListener("pagehide", () => {
  const tab = activeScoreTab(tabs);
  const snapshot = snapshotOf(tab);
  if (tab && snapshot) {
    tabs = updateTab(tabs, tab.key, snapshot);
    persistTabs();
  }
});

document.querySelectorAll<HTMLButtonElement>(".tab-page").forEach((button) => {
  const page = button.dataset.page === "favorites" ? FAVORITES : button.dataset.page === "gear" ? GEAR : LIBRARY;
  button.addEventListener("click", () => void switchTo(page));
});
initPanelNav(libraryPage, (panel) => {
  placeSearch();
  if (panel === "search") searchInput.focus();
  if (panel === "review") void loadReview(false);
  if (panel === "duplicates") void loadDuplicates(0);
  if (panel === "added") void loadAdded();
});
initPanelNav(favoritesPage, (panel) => {
  // Artists has its own search; the favorites' field is for the others.
  favoritesPage.classList.toggle("artists-shown", panel === "artists");
  favoritesPage.classList.toggle("tags-shown", panel === "tags");
  favoritesPage.classList.toggle("bands-shown", panel === "bands");
  favoritesPage.classList.toggle("gigs-shown", panel === "gigs");
  if (panel === "bands") void refreshBands();
  if (panel === "gigs") void bandStore.refresh().then(() => gigsPage.load());
  if (panel === "tags") void tagsPage.loadMissing();
  placeSearch();
  if (panel === "artists") void loadPinnedArtists();
});
initMenus();
refreshMenuBadges();
document.getElementById("jump-btn")!.addEventListener("click", openJumpDialog);

/** A session handed in the URL (`?id=`, e.g. a file passed on the command
 * line): the tab of that file when one is restored, else a new tab. */
async function adoptUrlSession(id: string): Promise<void> {
  let path: string | null = null;
  try {
    const res = await fetch(`/api/score/${id}/info`);
    if (!res.ok) {
      // A stale link (the server restarted): the restored tabs still are.
      await switchTo(tabs.active);
      return;
    }
    path = ((await res.json()) as { path?: string | null }).path ?? null;
  } catch {
    await switchTo(tabs.active);
    return;
  }
  const opened = openScoreTab(tabs, { sessionId: id, path, title: path ? baseName(path) : "" });
  await switchTo({ kind: "score", key: opened.tab.key }, opened.state);
}

// ── Start: restored tabs, a session from the URL ─────────────────────────────
renderTabs();
void refreshTags();
void refreshBands();
const urlId = new URLSearchParams(location.search).get("id");
if (urlId) void adoptUrlSession(urlId);
else void switchTo(tabs.active);
