// ワープのマーカーの帯のキー (src/logic/keymap.ts の表の一部)。帯はフォーカスを 1 つだけ持ち、どれを選んでいるかは、その帯が言う。
import { cmd, DELETE, pointer, TAB_THEN_ENTER, type Operation } from "./keyPress";
import { local } from "./localOps";
import { removeMarker } from "./warpCommands";

const PICK = "選んでいるマーカーは、画面だけの状態 (CLI は、マーカーを番号で直に指す)";
/** ワープの帯にある部品への行き方。 */
const IN_WARP = `オーディオクリップを選び、下の欄の「ワープ」の段で、${TAB_THEN_ENTER}`;

export const WARP_KEYS = [
  {
    id: "warp_marker_remove",
    label: "選んだワープのマーカーを消す",
    chords: DELETE,
    areas: ["warp"],
    repeat: false,
    produces: {
      kind: "actions",
      commands: ["warp_marker_remove"],
      build: ({ focus: { marker } }) => (marker ? [{ alone: removeMarker(marker.at, marker.marker) }] : []),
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
  pointer("warp_halve", "オーディオクリップの、もとのテンポを半分にする", ["clip_scale_warp"], IN_WARP),
  pointer("warp_double", "オーディオクリップの、もとのテンポを 2 倍にする", ["clip_scale_warp"], IN_WARP),
  pointer("warp_marker_add", "ワープのマーカーを足す", ["warp_marker_add"], IN_WARP),
  pointer(
    "warp_marker_beat",
    "選んだワープのマーカーの拍を打ち込む",
    ["warp_marker_move"],
    "マーカーの帯で選び、Enter か F2",
  ),
  pointer("warp_marker_delete", "選んだワープのマーカーを、ボタンで消す", ["warp_marker_remove"], IN_WARP),
] as const satisfies readonly Operation[];
