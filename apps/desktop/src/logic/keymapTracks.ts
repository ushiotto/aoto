// トラックの見出しのキー (src/logic/keymap.ts の表の一部)。見出しのどのボタンにフォーカスがあっても、そのトラックに効く: 中身を
// 決めるのは見出しの部品 (src/components/TrackHead.tsx)。同じキーは、マス目では、選んだクリップに効く (効く場所が違う)。
import { cmd, DELETE, key, TAB_THEN_ENTER, type Operation } from "./keyPress";
import { local } from "./localOps";

const PICK = "フォーカスを移すだけ (CLI は、トラックを番号か ID で直に指す)";
const head = "トラックの名前へ Tab で移り、キーを押す";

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
  {
    id: "track_move",
    label: "トラックを 1 つ左・右へ動かす。グループは、中身ごと (ポインターなら、名前をドラッグ)",
    chords: [cmd("ArrowLeft"), cmd("ArrowRight")],
    areas: ["track"],
    repeat: true,
    produces: {
      kind: "pointer",
      commands: ["track_move"],
      how: head,
      build: (context) => local(context.key === "ArrowLeft" ? "move_back" : "move_next")(context),
    },
  },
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
