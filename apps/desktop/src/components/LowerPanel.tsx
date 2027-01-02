import { useKeyTarget } from "../hooks/useKeyTarget";
import { useLineDoor } from "../hooks/useLineDoor";
import { LongReads } from "../hooks/useLongTempo";
import { useRollMemory } from "../hooks/useRollMemory";
import type { Session } from "../hooks/useSession";
import type { View } from "../types";
import { PianoRoll } from "./PianoRoll";

interface Props {
  session: Session;
  view: View;
  selected: Session["selected"];
}

/** 下の欄: 選んでいるクリップの中身。曲の画面で線の欄 (src/components/SongLinePanel.tsx) を開いているあいだは、出さない。 */
export function LowerPanel({ session, view, selected }: Props) {
  const memory = useRollMemory();
  const { roll, unopened, assets, takes, slices, midiFiles, song, songLine, showLine, grasp, overdub } = session;
  const { toggle } = useLineDoor(songLine, showLine);
  // クリップの線からも、A で曲の線へ。
  const target = useKeyTarget({ toggle_line: toggle }, { active: song });
  if (song && songLine.open) return null;
  return (
    <div className="roll-place" {...target}>
      <LongReads value={{ ...session.sounds.jobs, reading: session.reading }}>
        <PianoRoll
          memory={memory}
          view={roll.view ?? view}
          busy={roll.busy}
          unopened={unopened}
          selected={selected}
          assets={assets}
          takes={takes}
          slices={slices}
          midi={midiFiles.reading}
          page={song ? "song" : "session"}
          grasp={grasp}
          overdub={overdub}
          run={roll.run}
        />
      </LongReads>
    </div>
  );
}
