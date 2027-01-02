// ワープのマーカーの帯のキー (src/logic/keymap.ts の表の一部)。帯はフォーカスを 1 つだけ持ち、どれを選んでいるかは、その帯が言う。
import type { Action } from "./action";
import { cmd, DELETE, type Operation, type Produces } from "./keyPress";
import { pointer, request, TAB_THEN_ENTER } from "./keyRow";
import { turns } from "./keyTurns";
import { WAVE_KEYS } from "./keymapWave";
import { local } from "./localOps";
import type { Direction } from "./trackCommands";
import { hopMarker, removeMarker, stepMarker, type SeenMarker } from "./warpCommands";

const PICK = "選んでいるマーカーは、画面だけの状態 (CLI は、マーカーを番号で直に指す)";
/** ワープの帯にある部品への行き方。 */
const IN_WARP = `オーディオクリップを選び、下の欄の「ワープ」の段で、${TAB_THEN_ENTER}`;

const MARKER = "選んだワープのマーカーを、音の中で";
type Step = (seen: SeenMarker, direction: Direction) => Action;
const coarse: Step = (seen, direction) => stepMarker(seen, direction, false);
const fine: Step = (seen, direction) => stepMarker(seen, direction, true);

/** 選んだマーカーを動かす。続けて押せば、Undo の 1 段にまとまる。 */
const nudge = (direction: Direction, step: Step): Produces => ({
  kind: "actions",
  commands: ["warp_marker_move"],
  build: ({ focus: { marker } }) => (marker ? [step(marker, direction)] : []),
});

export const WARP_KEYS = [
  ...WAVE_KEYS,
  ...turns("warp_marker_step", { areas: ["warp"] }, [
    { way: "left", label: `${MARKER}、10 ms 前へ動かす (拍は変わらない)`, produces: nudge(-1, coarse) },
    { way: "right", label: `${MARKER}、10 ms うしろへ動かす (拍は変わらない)`, produces: nudge(1, coarse) },
  ]),
  ...turns("warp_marker_step_fine", { areas: ["warp"], held: { shift: true } }, [
    { way: "left", label: `${MARKER}、細かく (1 ms) 前へ動かす`, produces: nudge(-1, fine) },
    { way: "right", label: `${MARKER}、細かく (1 ms) うしろへ動かす`, produces: nudge(1, fine) },
  ]),
  ...turns("warp_marker_hop", { areas: ["warp"], held: { alt: true } }, [
    { way: "left", label: "選んだワープのマーカーを、前の打音の頭へ動かす", produces: nudge(-1, hopMarker) },
    { way: "right", label: "選んだワープのマーカーを、次の打音の頭へ動かす", produces: nudge(1, hopMarker) },
  ]),
  {
    id: "warp_marker_remove",
    label: "選んだワープのマーカーを消す",
    chords: DELETE,
    areas: ["warp"],
    repeat: false,
    produces: {
      kind: "actions",
      commands: ["warp_marker_remove"],
      build: ({ focus: { marker } }) => (marker ? [removeMarker(marker)] : []),
    },
  },
  {
    id: "warp_marker_next",
    label: "次のワープのマーカーを選ぶ",
    chords: [cmd("ArrowRight")],
    areas: ["warp"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("next") },
  },
  {
    id: "warp_marker_previous",
    label: "前のワープのマーカーを選ぶ",
    chords: [cmd("ArrowLeft")],
    areas: ["warp"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous") },
  },
] as const satisfies readonly Operation[];

export const WARP = [
  pointer(
    "clip_warp",
    "オーディオクリップを、曲のテンポに合わせて伸び縮みさせる・させない",
    ["clip_set_warp"],
    IN_WARP,
  ),
  pointer(
    "warp_tempo",
    "オーディオクリップの、もとのテンポを決める (BPM か、区間の小節の数で)",
    ["clip_set_warp_tempo", "clip_set_warp_bars"],
    "オーディオクリップの「ワープ」の段の欄へ Tab で移り、書いて Enter",
  ),
  pointer(
    "warp_heard",
    "オーディオクリップの音から聞こえたテンポ (か、ファイルの名前のテンポ) を使う",
    ["clip_set_warp_tempo", "clip_set_start", "clip_set_length"],
    IN_WARP,
  ),
  request(
    "tempo_hear",
    "メモリに入らない長いオーディオクリップの、テンポを聞く (ファイルを読む仕事になる)",
    ["clip_tempo"],
    "aoto --live clip-tempo <TRACK> <SCENE>",
  ),
  pointer("warp_halve", "オーディオクリップの、もとのテンポを半分にする", ["clip_scale_warp"], IN_WARP),
  pointer("warp_double", "オーディオクリップの、もとのテンポを 2 倍にする", ["clip_scale_warp"], IN_WARP),
  pointer("warp_marker_add", "ワープのマーカーを足す", ["warp_marker_add"], IN_WARP),
  pointer(
    "warp_marker_drag",
    "ワープのマーカーを、音の中で動かす (打音の頭に合う。⌘ で合わせない)",
    ["warp_marker_move"],
    "マーカーの帯で選び、{warp_marker_step_left} と {warp_marker_step_right}",
  ),
  pointer(
    "warp_marker_beat",
    "選んだワープのマーカーの拍を打ち込む",
    ["warp_marker_move"],
    "マーカーの帯で選び、Enter か {rename}",
  ),
  pointer("warp_marker_delete", "選んだワープのマーカーを、ボタンで消す", ["warp_marker_remove"], IN_WARP),
] as const satisfies readonly Operation[];
