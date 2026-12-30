// ドラムのパッドを撮る状態。台本は visual/scripts/dialogs.ts (crates/aoto-harness/tests/gui_dialogs/pads.rs)。
import type { Shot } from "./shots";

const OPEN = ["Kit のデバイスチェーン", "Kit 1 Source"];

export const PAD_SHOTS: Shot[] = [
  {
    name: "pads-none",
    shows: "パッドのないドラム: 空のマス目と、選んだマスにパッドを足すボタン",
    script: "demo",
    dialogs: { script: "pads_none", presses: OPEN, shows: null },
    seen: { ".pad-cell": 16, "[data-operation=pad_add]": 1 },
  },
  {
    name: "pads",
    shows:
      "ドラムのキット: 名前とノート、重なった枚数、止めあう組。ミュート・音なし・ファイルなしは、マスにわけが出る。選んだパッドの波形",
    script: "demo",
    dialogs: { script: "pads", presses: OPEN, shows: null },
    seen: { ".pad-cell": 16, "[data-operation=pad_play]": 1 },
  },
  {
    name: "pads-layers",
    shows: "強さで分けたスネア: 選んだマスに重なったパッドを、強さの範囲のボタンで選ぶ",
    script: "demo",
    dialogs: { script: "pads", presses: OPEN, shows: null },
    pad: "D1 Snare soft、2 枚",
    seen: { ".pad-cell": 16, "[data-operation=pad_play]": 1 },
  },
  {
    name: "pads-exits",
    shows: "パッドの出口: 選んだスネアは 2 本めのチェーンだけに出る。マスに行き先の番号",
    script: "demo",
    dialogs: { script: "pads_exits", presses: OPEN, shows: null },
    pad: "D1 Snare、出口 2 Drive",
    seen: { ".pad-exit": 1 },
  },
  {
    name: "pads-exits-resting",
    shows: "休んでいる出口: 音源とラックのあいだにデバイスがあるので、マスにも欄にも「休み」と出る",
    script: "demo",
    dialogs: { script: "pads_exits_resting", presses: OPEN, shows: null },
    pad: "D1 Snare、出口 ラック 1 の 2 Drive は休み",
    seen: { ".pad-exit": 1 },
  },
  {
    name: "pads-exits-rack",
    shows: "ドラムのラック: チェーンの行の下に、どのパッドが入るかが、いつも出る",
    script: "demo",
    dialogs: { script: "pads_exits", presses: ["Kit のデバイスチェーン"], shows: null },
    seen: { ".chain-hears": 2 },
  },
  {
    name: "pads-exits-resting-rack",
    shows: "出口の休んでいるラック: 名指しされているチェーンに、休みと、その枚数が出る",
    script: "demo",
    dialogs: { script: "pads_exits_resting", presses: ["Kit のデバイスチェーン"], shows: null },
    seen: { ".chain-hears": 1 },
  },
  {
    name: "sounds-pads",
    shows: "音を探す欄: 選んでいるドラムのパッドも出る。見つけた音を、空のマスの上まで運んでいる",
    script: "demo",
    dialogs: { script: "sounds_pads", presses: ["音を探す"], slot: { right: 0, down: 0 }, shows: null },
    carries: { from: { sound: "Snare" }, to: { pad: "C#1 空" } },
    seen: { ".pad-cell": 16 },
  },
  {
    name: "files-over-pads",
    shows:
      "Finder から 3 つ、ドラムのマスの上まで運んだ: 新しいパッドになる空のマスすべてに印。埋まっているマスは飛ばす",
    script: "demo",
    dialogs: { script: "pads", presses: OPEN, shows: null },
    files: { names: ["Hat.wav", "Kick.wav", "Snare.wav"], to: { pad: "C#1 空" } },
    seen: { ".pad-cell.landing": 3, ".drop-note": 1 },
  },
  {
    name: "sounds-pads-chosen",
    shows: "ドラムのパッドのそばで音を選んだところ: 選んだマスの名前の出ているボタンで、そのパッドに入れる",
    script: "demo",
    dialogs: {
      script: "sounds_pads",
      presses: ["音を探す"],
      slot: { right: 0, down: 0 },
      sound: { name: "Amen", presses: [] },
      shows: null,
    },
    // マスと選んだ音が両方出ても、選んだ行は見えている。
    seen: { ".pad-cell": 16, "[data-operation=sound_import]": 4, ".sound-row[aria-selected=true]": 1 },
  },
];
