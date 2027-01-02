// 音を探す欄のキー (src/logic/keymap.ts の表の一部)。一覧はフォーカスを 1 つだけ持ち、どの音を選んでいるかは、その一覧が言う。
// Enter (選んだ音を、選んだ空のスロットに置く) は、表の「確定する」。→ と ← は、選んだ音を鳴らす・止める。Space は、ここでも曲の再生と停止。
import { key, type Operation } from "./keyPress";
import { request, TAB_THEN_ENTER } from "./keyRow";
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
    fixed: "dialog",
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
  {
    id: "sound_play",
    label: "選んだ音を、取り込まずに鳴らす (鳴っているあいだは、頭から)",
    chords: [key("ArrowRight")],
    areas: ["browser"],
    repeat: false,
    produces: {
      kind: "request",
      ops: ["sound_play"],
      cli: "aoto --live sound-play <PATH> --seen <SEEN> [--over]",
      how: TAB_THEN_ENTER,
      build: local("play"),
    },
  },
  {
    id: "sound_stop",
    label: "鳴らしている音を止める",
    chords: [key("ArrowLeft")],
    areas: ["browser"],
    repeat: false,
    produces: {
      kind: "request",
      ops: ["sound_stop"],
      cli: "aoto --live sound-stop",
      how: TAB_THEN_ENTER,
      build: local("stop"),
    },
  },
] as const satisfies readonly Operation[];

export const BROWSER = [
  request(
    "sound_level",
    "取り込む前の音を鳴らす大きさを変える",
    ["sound_play_set"],
    "aoto --live sound-play-set --level=<DB>",
  ),
  request(
    "sound_on_choosing",
    "選んだら鳴らすかを切り替える",
    ["sound_play_set"],
    "aoto --live sound-play-set --on-choosing=<true|false>",
  ),
  request(
    "sound_follow_tempo",
    "取り込む前の音を、曲のテンポに合わせて鳴らすかを切り替える",
    ["sound_play_set"],
    "aoto --live sound-play-set --follow-tempo=<true|false>",
  ),
  request(
    "sound_choose",
    "見つけた音を選んで、波形を見る (「選んだら鳴らす」が入なら、鳴らす)",
    ["sound_outline", "sound_play", "sound_stop"],
    "aoto --live sound-outline <PATH> --seen <SEEN> / aoto --live sound-play <PATH> --seen <SEEN> / aoto --live sound-stop",
  ),
  request(
    "sound_reread",
    "選んだ音の波形を、もう 1 度読む",
    ["sound_outline"],
    "aoto --live sound-outline <PATH> --seen <SEEN>",
  ),
  request(
    "sound_import",
    `見つけた音を、名前の出ている行き先へ取り込むか、切り分けてドラムのトラックにする (音を探す欄で音を選び、${TAB_THEN_ENTER})`,
    ["asset_import"],
    "aoto --live asset-import <PATH> --seen <SEEN> [--track <TRACK> --scene <SCENE>] / aoto --live sound-slice <PATH> <SCENE> --seen <SEEN>",
  ),
] as const satisfies readonly Operation[];
