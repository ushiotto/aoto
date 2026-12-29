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
  const { roll, unopened, assets, takes, song, songLine, grasp } = session;
  if (song && songLine.open) return null;
  return (
    <div className="roll-place">
      <PianoRoll
        memory={memory}
        view={roll.view ?? view}
        busy={roll.busy}
        unopened={unopened}
        selected={selected}
        assets={assets}
        takes={takes}
        page={song ? "song" : "session"}
        grasp={grasp}
        run={roll.run}
      />
    </div>
  );
}
