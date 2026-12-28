// 曲の画面のキーとボタン (src/logic/keymap.ts の表の一部)。どの画面を開いているか・どこを見ているかは、画面だけのもので、アプリには何も送らない。
import { cmd, key, screenOnly, shift, type Operation } from "./keyPress";
import { local } from "./localOps";

const PAGE = "どの画面を開いているかは、画面だけの状態";
const SIGHT = "曲のどこを見ているかは、画面だけの状態 (スクロールと同じ)";

export const SONG_KEYS = [
  {
    id: "page_session",
    label: "セッションの画面を開く",
    chords: [cmd("1")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PAGE, build: () => ({ type: "page", song: false }) },
  },
  {
    id: "page_song",
    label: "曲の画面を開く",
    chords: [cmd("2")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "ui", reason: PAGE, build: () => ({ type: "page", song: true }) },
  },
  {
    id: "song_zoom_in",
    label: "曲を拡大する (曲の上でピンチか、⌘ を押してホイール)",
    chords: [shift("+"), key("+"), key("=")],
    areas: ["song"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_in") },
  },
  {
    id: "song_zoom_out",
    label: "曲を縮小する",
    chords: [key("-")],
    areas: ["song"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_out") },
  },
  {
    id: "song_whole",
    label: "曲の全体を見せる",
    chords: [key("0")],
    areas: ["song"],
    repeat: false,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_whole") },
  },
] as const satisfies readonly Operation[];

/** キーのない行。 */
export const SONGS = [
  screenOnly("song_playhead", "曲の画面で、再生位置のところへ動く", SIGHT),
] as const satisfies readonly Operation[];
