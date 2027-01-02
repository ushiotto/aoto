// ワープのマーカーの帯のキー (src/logic/keymap.ts の表の一部)。帯はフォーカスを 1 つだけ持ち、どれを選んでいるかは、その帯が言う。
import type { Action } from "./action";
import {
  cmd,
  DELETE,
  key,
  option,
  shift,
  pointer,
  request,
  TAB_THEN_ENTER,
  type Context,
  type Operation,
} from "./keyPress";
import { WAVE_KEYS } from "./keymapWave";
import { local } from "./localOps";
import type { Direction } from "./trackCommands";
import { hopMarker, removeMarker, stepMarker, type SeenMarker } from "./warpCommands";

const PICK = "選んでいるマーカーは、画面だけの状態 (CLI は、マーカーを番号で直に指す)";
/** ワープの帯にある部品への行き方。 */
const IN_WARP = `オーディオクリップを選び、下の欄の「ワープ」の段で、${TAB_THEN_ENTER}`;

/** 選んだマーカーを、左右の矢印で動かす。続けて押せば、Undo の 1 段にまとまる。 */
const nudge =
  (step: (seen: SeenMarker, direction: Direction) => Action) =>
  ({ key: pressed, focus: { marker } }: Context): readonly Action[] =>
    marker ? [step(marker, pressed === "ArrowRight" ? 1 : -1)] : [];

export const WARP_KEYS = [
  ...WAVE_KEYS,
  {
    id: "warp_marker_step",
    label: "選んだワープのマーカーを、音の中で動かす (←→ 10 ms。拍は変わらない)",
    chords: [key("ArrowLeft"), key("ArrowRight")],
    areas: ["warp"],
    repeat: true,
    produces: {
      kind: "actions",
      commands: ["warp_marker_move"],
      build: nudge((seen, direction) => stepMarker(seen, direction, false)),
    },
  },
  {
    id: "warp_marker_step_fine",
    label: "選んだワープのマーカーを、音の中で細かく動かす (←→ 1 ms)",
    chords: [shift("ArrowLeft"), shift("ArrowRight")],
    areas: ["warp"],
    repeat: true,
    produces: {
      kind: "actions",
      commands: ["warp_marker_move"],
      build: nudge((seen, direction) => stepMarker(seen, direction, true)),
    },
  },
  {
    id: "warp_marker_hop",
    label: "選んだワープのマーカーを、前・次の打音の頭へ動かす",
    chords: [option("ArrowLeft"), option("ArrowRight")],
    areas: ["warp"],
    repeat: true,
    produces: { kind: "actions", commands: ["warp_marker_move"], build: nudge(hopMarker) },
  },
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
    "マーカーの帯で選び、← →",
  ),
  pointer(
    "warp_marker_beat",
    "選んだワープのマーカーの拍を打ち込む",
    ["warp_marker_move"],
    "マーカーの帯で選び、Enter か {rename}",
  ),
  pointer("warp_marker_delete", "選んだワープのマーカーを、ボタンで消す", ["warp_marker_remove"], IN_WARP),
] as const satisfies readonly Operation[];
