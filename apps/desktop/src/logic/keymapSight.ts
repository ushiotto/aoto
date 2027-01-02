// 曲の見ている範囲を動かすキーと、手つき (src/logic/keymapSong.ts の一部)。どれも画面だけのもので、依頼にはならない。
import { key, shift, type Operation } from "./keyPress";
import { screenOnly } from "./keyRow";
import { local } from "./localOps";

const SIGHT = "曲のどこを見ているかは、画面だけの状態 (スクロールと同じ)";

export const SIGHT_KEYS = [
  {
    id: "song_zoom_in",
    label: "曲を拡大する (曲の上でピンチか、⌘ を押してホイール)",
    chords: [shift("+"), key("+"), key("=")],
    areas: ["song", "line"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_in") },
  },
  {
    id: "song_zoom_out",
    label: "曲を縮小する",
    chords: [key("-")],
    areas: ["song", "line"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_out") },
  },
  {
    id: "song_whole",
    label: "曲の全体を見せる",
    chords: [key("0")],
    areas: ["song", "line"],
    repeat: false,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_whole") },
  },
  {
    id: "song_half_back",
    label: "曲の見ているところを、見えている幅の半分だけ前へ動かす",
    chords: [key("PageUp")],
    areas: ["song", "line"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("half_back") },
  },
  {
    id: "song_half_next",
    label: "曲の見ているところを、見えている幅の半分だけ先へ動かす",
    chords: [key("PageDown")],
    areas: ["song", "line"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("half_next") },
  },
] as const satisfies readonly Operation[];

/** キーのない行。 */
export const SIGHTS = [
  screenOnly("song_playhead", "曲の画面で、再生位置のところへ動く", SIGHT),
  screenOnly(
    "song_overview",
    "曲の全体の帯で、見ているところを動かす (枠を横へ引くと動き、下へ引くと拡大、上へ引くと縮小。枠の端を引くと、その端だけ。枠の外を押すと、そこへ)",
    SIGHT,
    "曲の画面で {song_half_back} と {song_half_next}、{song_zoom_in} と {song_zoom_out}",
  ),
] as const satisfies readonly Operation[];
