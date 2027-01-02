// トラックの見出しのキー (src/logic/keymap.ts の表の一部)。見出しのどのボタンにフォーカスがあっても、そのトラックに効く: 中身を
// 決めるのは見出しの部品 (src/components/TrackHead.tsx)。同じキーは、マス目では、選んだクリップに効く (効く場所が違う)。
import { cmd, DELETE, key, type Operation, type Produces } from "./keyPress";
import { TAB_THEN_ENTER } from "./keyRow";
import { turns } from "./keyTurns";
import type { LocalOp } from "./localOp";
import { local } from "./localOps";

const PICK = "フォーカスを移すだけ (CLI は、トラックを番号か ID で直に指す)";
const head = "トラックの名前へ Tab で移り、キーを押す";

const WHOLE = "グループは、中身ごと (ポインターなら、名前をドラッグ)";
const move = (op: LocalOp): Produces => ({ kind: "pointer", commands: ["track_move"], how: head, build: local(op) });

export const TRACK_KEYS = [
  {
    id: "track_next",
    label: "右のトラックの見出しへ移る",
    chords: [key("ArrowRight")],
    areas: ["track"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("next") },
  },
  {
    id: "track_previous",
    label: "左のトラックの見出しへ移る",
    chords: [key("ArrowLeft")],
    areas: ["track"],
    repeat: true,
    produces: { kind: "ui", reason: PICK, build: local("previous") },
  },
  ...turns("track_move", { areas: ["track"], held: { meta: true } }, [
    { way: "left", label: `トラックを 1 つ左へ動かす。${WHOLE}`, produces: move("move_back") },
    { way: "right", label: `トラックを 1 つ右へ動かす。${WHOLE}`, produces: move("move_next") },
  ]),
  {
    id: "track_duplicate",
    label: "トラックを、中身ごとすぐ右に複製する (曲を鳴らしていれば、写しも鳴る)",
    chords: [cmd("d")],
    areas: ["track"],
    repeat: false,
    produces: { kind: "pointer", commands: ["track_duplicate"], how: head, build: local("duplicate") },
  },
  {
    id: "track_remove",
    label: "トラックを消す (確かめてから)",
    chords: DELETE,
    areas: ["track"],
    repeat: false,
    produces: { kind: "pointer", commands: ["track_remove"], how: TAB_THEN_ENTER, build: local("remove") },
  },
] as const satisfies readonly Operation[];
