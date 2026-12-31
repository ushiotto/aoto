// キーの表のうち、選んだ曲の配置を直すもの。
import { cmd, DELETE, option, type Chord, type Context, type Operation, type UiOp } from "./keyPress";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const ON_PLACE = "曲の画面で配置を選んで押す";

/** 矢印の向きごとの操作。 */
const towards =
  (ops: Readonly<Record<string, LocalOp>>) =>
  (context: Context): UiOp | null => {
    const op = ops[context.key];
    return op === undefined ? null : local(op)(context);
  };
const sideways = (held: Omit<Chord, "key">): Chord[] => [
  { key: "ArrowLeft", ...held },
  { key: "ArrowRight", ...held },
];

export const PLACE_KEYS = [
  {
    id: "placement_all",
    label:
      "曲の配置をすべて選ぶ (見えていないトラックのものも。ポインターなら、⇧ か ⌘ を押しながら押して足す・外す、空いたところから囲む)",
    chords: [cmd("a")],
    areas: ["song"],
    repeat: false,
    produces: {
      kind: "ui",
      reason: "選択は画面だけの状態 (CLI は、配置を clip:<id> の並びか all で直に指す)",
      build: local("select_all"),
    },
  },
  {
    id: "placement_remove",
    label: "選んだ配置を、曲から消す (1 つなら、選択は次の配置へ。いくつもなら、全部)",
    chords: DELETE,
    areas: ["song"],
    repeat: false,
    produces: {
      kind: "pointer",
      commands: ["arrange_remove", "placements_remove"],
      how: ON_PLACE,
      build: local("remove"),
    },
  },
  {
    id: "placement_duplicate",
    label:
      "選んだ配置を (いくつもなら、まとめて) すぐ後ろに複製して、そちらを選ぶ (切るものがあれば、見せるだけ。もう 1 度押すと決まる)",
    chords: [cmd("d")],
    areas: ["song"],
    repeat: false,
    produces: {
      kind: "pointer",
      commands: ["arrange_duplicate", "placements_copy"],
      how: ON_PLACE,
      build: local("duplicate"),
    },
  },
  {
    id: "placement_split",
    label: "選んだ配置を、再生位置で分ける",
    chords: [cmd("e")],
    areas: ["song"],
    repeat: false,
    produces: { kind: "pointer", commands: ["arrange_split"], how: ON_PLACE, build: local("split") },
  },
  {
    id: "placement_step",
    label:
      "選んだ配置を (いくつもなら、まとめて)、前・次の線か、上・下のトラックへ動かす (切るものがあれば、見せるだけ。もう 1 度押すと決まる)",
    chords: ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].map((arrow) => option(arrow)),
    areas: ["song"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["arrange_move", "placements_move"],
      how: ON_PLACE,
      build: towards({ ArrowLeft: "move_back", ArrowRight: "move_next", ArrowUp: "move_up", ArrowDown: "move_down" }),
    },
  },
  {
    id: "placement_end",
    label: "選んだ配置の終わりを、前・次の線へ (切るものがあれば、見せるだけ。もう 1 度押すと決まる)",
    chords: sideways({ alt: true, shift: true }),
    areas: ["song"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["arrange_trim"],
      how: ON_PLACE,
      build: towards({ ArrowLeft: "end_back", ArrowRight: "end_next" }),
    },
  },
  {
    id: "placement_start",
    label: "選んだ配置の始まりを、前・次の線へ (切るものがあれば、見せるだけ。もう 1 度押すと決まる)",
    chords: sideways({ meta: true, shift: true }),
    areas: ["song"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["arrange_trim"],
      how: ON_PLACE,
      build: towards({ ArrowLeft: "start_back", ArrowRight: "start_next" }),
    },
  },
  {
    id: "placement_fade_in",
    label: "選んだ音の配置の、入りのフェードが終わるところを、前・次の線へ (フェードは、配置の全体に 1 度だけ)",
    chords: sideways({ alt: true, meta: true }),
    areas: ["song"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["arrange_fade"],
      how: ON_PLACE,
      build: towards({ ArrowLeft: "fade_in_back", ArrowRight: "fade_in_next" }),
    },
  },
  {
    id: "placement_fade_out",
    label: "選んだ音の配置の、終わりのフェードが始まるところを、前・次の線へ",
    chords: sideways({ alt: true, meta: true, shift: true }),
    areas: ["song"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["arrange_fade"],
      how: ON_PLACE,
      build: towards({ ArrowLeft: "fade_out_back", ArrowRight: "fade_out_next" }),
    },
  },
] as const satisfies readonly Operation[];
