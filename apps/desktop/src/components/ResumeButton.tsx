import { useDriven } from "../hooks/useDriven";
import type { Action } from "../logic/action";
import { partOf, type Lane } from "../logic/lane";
import { RESUME_ALL, resumeLane } from "../logic/laneCommands";
import type { View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: Pick<View, "playhead">;
  run: (action: Action) => void;
}

/** 手で上書きした値を、すべてエンベロープに戻すボタン。上書きがあるあいだだけ、帯の端に出る。 */
export function ResumeButton({ view, run }: Props) {
  const { overrides = [] } = view.playhead;
  if (overrides.length === 0) return null;
  const label = `手で上書きした ${overrides.length} つの値を、エンベロープに戻す`;
  return (
    <OpButton
      operation="envelope_resume_all"
      className="by-hand"
      aria-label="上書きをエンベロープに戻す"
      title={label}
      onClick={() => {
        run(RESUME_ALL);
      }}
    >
      ↺<span className="wide-only"> Env</span>
    </OpButton>
  );
}

interface LaneProps {
  lane: Lane;
  run: (action: Action) => void;
}

/** 開いている線の値だけを、エンベロープに戻すボタン。手で上書きしているあいだだけ、線の道具の帯に出る。 */
export function LaneResume({ lane, run }: LaneProps) {
  const drive = useDriven(partOf(lane));
  if (!drive.byHand) return null;
  return (
    <OpButton
      operation="envelope_resume"
      className="by-hand"
      title={drive.note}
      onClick={() => {
        run(resumeLane(lane));
      }}
    >
      線に戻す
    </OpButton>
  );
}
