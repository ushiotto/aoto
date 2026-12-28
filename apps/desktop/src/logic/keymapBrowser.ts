// 音を探す欄のキー (src/logic/keymap.ts の表の一部)。一覧はフォーカスを 1 つだけ持ち、どの音を選んでいるかは、その一覧が言う。
// Enter (選んだ音を、選んだ空のスロットに置く) は、表の「確定する」。Space は、ここでも曲の再生と停止。
import { key, request, TAB_THEN_ENTER, type Operation } from "./keyPress";
import { local } from "./localOps";

const PICK = "選んでいる音は、画面だけの状態 (CLI は、音をファイルの場所で直に指す)";

export const BROWSER_KEYS = [
  {
    id: "sound_next",
    label: "次の音を選ぶ (探す欄からは、はじめの音へ移る)",
    chords: [key("ArrowDown")],
    areas: ["browser"],
    repeat: true,
    typing: true,
    produces: { kind: "ui", reason: PICK, build: local("next") },
  },
  {
    id: "sound_previous",
    label: "前の音を選ぶ",
    chords: [key("ArrowUp")],
    areas: ["browser"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous") },
  },
  {
    id: "sound_next_page",
    label: "1 ページ先の音を選ぶ",
    chords: [key("PageDown")],
    areas: ["browser"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("next_page") },
  },
  {
    id: "sound_previous_page",
    label: "1 ページ前の音を選ぶ",
    chords: [key("PageUp")],
    areas: ["browser"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous_page") },
  },
] as const satisfies readonly Operation[];

export const BROWSER = [
  request(
    "sound_choose",
    "見つけた音を選んで、波形を見る",
    ["sound_outline"],
    "aoto --live sound-outline <PATH> --seen <SEEN>",
  ),
  request(
    "sound_reread",
    "選んだ音の波形を、もう 1 度読む",
    ["sound_outline"],
    "aoto --live sound-outline <PATH> --seen <SEEN>",
  ),
  request(
    "sound_import",
    `見つけた音を、名前の出ている行き先へ取り込む (音を探す欄で音を選び、${TAB_THEN_ENTER})`,
    ["asset_import"],
    "aoto --live asset-import <PATH> --seen <SEEN> [--track <TRACK> --scene <SCENE>]",
  ),
] as const satisfies readonly Operation[];
