// 波形の見ている範囲のキー (src/logic/keymap.ts の表の一部)。範囲は画面だけのもので、アプリには何も送らない。
import { key, shift, type Operation } from "./keyPress";
import { screenOnly } from "./keyRow";
import { local } from "./localOps";

const SIGHT = "波形のどこを見ているかは、画面だけの状態 (スクロールと同じ)";

export const WAVE_KEYS = [
  {
    id: "wave_zoom_in",
    label: "オーディオクリップの波形を拡大する (波形の上でピンチか、⌘ を押してホイール)",
    // `+` は、配列によって ⇧ が要る。US 配列では、⇧ なしの同じキーが `=`。
    chords: [shift("+"), key("+"), key("=")],
    areas: ["clip", "warp", "slice"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_in") },
  },
  {
    id: "wave_zoom_out",
    label: "オーディオクリップの波形を縮小する",
    chords: [key("-")],
    areas: ["clip", "warp", "slice"],
    repeat: true,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_out") },
  },
  {
    id: "wave_whole",
    label: "オーディオクリップの波形を、全体が見えるように戻す",
    chords: [key("0")],
    areas: ["clip", "warp", "slice"],
    repeat: false,
    produces: { kind: "ui", reason: SIGHT, build: local("zoom_whole") },
  },
] as const satisfies readonly Operation[];

/** キーのない行。 */
export const WAVES = [
  screenOnly("wave_beyond", "オーディオクリップの波形で、見えていないハンドルかマーカーのところへ動く", SIGHT),
] as const satisfies readonly Operation[];
