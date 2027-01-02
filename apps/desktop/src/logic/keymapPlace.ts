// キーの表のうち、選んだ曲の配置を直すもの。
import { cmd, DELETE, type CommandType, type Operation, type Produces } from "./keyPress";
import { turns } from "./keyTurns";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const ON_PLACE = "曲の画面で配置を選んで押す";

const CHOSEN = "選んだ配置を (いくつもなら、まとめて)";
const CUTS = "(切るものがあれば、見せるだけ。もう 1 度押すと決まる)";
const MOVES = ["arrange_move", "placements_move"] as const;

const place = (commands: readonly CommandType[], op: LocalOp): Produces => ({
  kind: "pointer",
  commands,
  how: ON_PLACE,
  build: local(op),
});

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
  ...turns("placement_step", { areas: ["song"], held: { alt: true } }, [
    { way: "left", label: `${CHOSEN}、前の線へ動かす ${CUTS}`, produces: place(MOVES, "move_back") },
    { way: "right", label: `${CHOSEN}、次の線へ動かす ${CUTS}`, produces: place(MOVES, "move_next") },
    { way: "up", label: `${CHOSEN}、上のトラックへ動かす ${CUTS}`, produces: place(MOVES, "move_up") },
    { way: "down", label: `${CHOSEN}、下のトラックへ動かす ${CUTS}`, produces: place(MOVES, "move_down") },
  ]),
  ...turns("placement_end", { areas: ["song"], held: { alt: true, shift: true } }, [
    { way: "left", label: `選んだ配置の終わりを、前の線へ ${CUTS}`, produces: place(["arrange_trim"], "end_back") },
    { way: "right", label: `選んだ配置の終わりを、次の線へ ${CUTS}`, produces: place(["arrange_trim"], "end_next") },
  ]),
  ...turns("placement_start", { areas: ["song"], held: { meta: true, shift: true } }, [
    { way: "left", label: `選んだ配置の始まりを、前の線へ ${CUTS}`, produces: place(["arrange_trim"], "start_back") },
    { way: "right", label: `選んだ配置の始まりを、次の線へ ${CUTS}`, produces: place(["arrange_trim"], "start_next") },
  ]),
  ...turns("placement_fade_in", { areas: ["song"], held: { alt: true, meta: true } }, [
    {
      way: "left",
      label: `選んだ音の配置の、入りのフェードが終わるところを、前の線へ (フェードは、配置の全体に 1 度だけ)`,
      produces: place(["arrange_fade"], "fade_in_back"),
    },
    {
      way: "right",
      label: `選んだ音の配置の、入りのフェードが終わるところを、次の線へ (フェードは、配置の全体に 1 度だけ)`,
      produces: place(["arrange_fade"], "fade_in_next"),
    },
  ]),
  ...turns("placement_fade_out", { areas: ["song"], held: { alt: true, meta: true, shift: true } }, [
    {
      way: "left",
      label: `選んだ音の配置の、終わりのフェードが始まるところを、前の線へ`,
      produces: place(["arrange_fade"], "fade_out_back"),
    },
    {
      way: "right",
      label: `選んだ音の配置の、終わりのフェードが始まるところを、次の線へ`,
      produces: place(["arrange_fade"], "fade_out_next"),
    },
  ]),
] as const satisfies readonly Operation[];
