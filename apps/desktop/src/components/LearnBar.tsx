import { useMidiStatus, type Midi } from "../hooks/useMidi";
import { PRESSES, usePressOwner } from "../hooks/usePresses";
import { learningLabel, learningNote } from "../logic/mapping";
import { endedText } from "../logic/pressOwner";
import type { Project } from "../types";
import { OpButton } from "./OpButton";

/** CLI が割り当てを始めたのに、割り当ての欄が出ていないとき: 部品を押しても、選ぶだけになっているので、そのことと、やめるボタンを出す。 */
export function LearnBar({ project, midi }: { project: Project; midi: Midi }) {
  const { mode, panel } = usePressOwner();
  return mode.kind === "midi" && !panel ? <Bar project={project} midi={midi} /> : null;
}

function Bar({ project, midi }: { project: Project; midi: Midi }) {
  const owning = usePressOwner();
  const { status } = useMidiStatus(midi);
  const about = learningNote(status);
  return (
    <section className="recording-bar" aria-label="MIDI の割り当て待ち">
      <output className="recording-said">
        <span className="recording-title">MIDI の割り当て: {learningLabel(project, status)}</span>
        <span className="recording-notes">
          {endedText(owning, "midi")}つまみかパッドを動かしてください。画面の部品を押すと、先が替わります
          {about !== null && `。${about}`}
        </span>
      </output>
      <OpButton operation="mapping_learn" title="割り当てを待つのをやめる (Esc)" onClick={PRESSES.stop}>
        やめる
      </OpButton>
    </section>
  );
}
