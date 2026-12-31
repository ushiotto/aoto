import type { Action } from "../logic/action";
import type { NoteChoice } from "../logic/noteChoice";
import type { ClipTarget } from "../logic/rollDrag";
import { transformChosen } from "../logic/transformNotes";
import { OpButton } from "./OpButton";

interface Props {
  target: ClipTarget;
  /** 選んでいるノート。なければ、押せない。 */
  choice: NoteChoice | null;
  run: (action: Action) => void;
}

const KINDS = [
  { operation: "note_double", how: "double", face: "×2", label: "ノートの時間を 2 倍にする" },
  { operation: "note_halve", how: "halve", face: "÷2", label: "ノートの時間を半分にする" },
  { operation: "note_reverse", how: "reverse", face: "逆順", label: "ノートの前後を逆にする" },
  { operation: "note_invert", how: "invert", face: "反転", label: "ノートを上下に返す" },
] as const;

/** 選んだノートの形を変えるボタン。 */
export function TransformButtons({ target, choice, run }: Props) {
  return KINDS.map(({ operation, how, face, label }) => (
    <OpButton
      key={how}
      operation={operation}
      aria-label={label}
      disabled={choice === null}
      onClick={() => {
        if (choice !== null) run(transformChosen(target, choice, how));
      }}
    >
      {face}
    </OpButton>
  ));
}
