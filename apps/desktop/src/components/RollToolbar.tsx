import type { TakeActions } from "../hooks/useTakes";
import type { NoteClip } from "../logic/clips";
import { laneOf, type LanePick } from "../logic/lane";
import { clearNotes, type ClipTarget } from "../logic/rollDrag";
import { hiddenCount } from "../logic/rollMath";
import { slotOf } from "../logic/slots";
import type { Track, View } from "../types";
import type { Action } from "../logic/action";
import { ClipBar, type NoteTools } from "./ClipBar";
import { EnvelopeLane } from "./EnvelopeLane";
import { EnvelopePick } from "./EnvelopePick";
import { OpButton } from "./OpButton";
import { RecordNotes, type RecordNotesProps } from "./RecordNotes";

export interface RollToolbarProps extends Pick<RecordNotesProps, "noteGrid"> {
  view: View;
  track: Track;
  clip: NoteClip;
  target: ClipTarget;
  lanes: LanePick;
  lowest: number;
  notes: NoteTools;
  takes: Pick<TakeActions, "record" | "unstarted">;
  onShiftOctave: (octaves: number) => void;
  run: (action: Action) => void;
}

/**
 * ピアノロールの上の帯: どのクリップにもあるもの ({@link ClipBar}) と、ノートの表示範囲・消去のボタン。開いていれば、その下に、
 * エンベロープの欄。
 */
export function RollToolbar(props: RollToolbarProps) {
  const { view, track, clip, target, lanes, lowest, notes, noteGrid, takes, onShiftOctave, run } = props;
  // 曲に置いたクリップには、録れない: 録音は、スロットだけを名指せる。
  const at = slotOf(view.project, clip.id);
  const hidden = hiddenCount(clip.notes, lowest);
  const info = `${clip.length_beats} 拍 · ${clip.notes.length} ノート${hidden > 0 ? ` (${hidden} 個は表示範囲外)` : ""}`;
  const lane = laneOf(view.project, track, clip, lanes.shown);
  const erase = (
    <OpButton
      operation="notes_clear"
      onClick={() => {
        run(clearNotes(target));
      }}
    >
      全消去
    </OpButton>
  );
  return (
    <>
      <ClipBar
        project={view.project}
        track={track}
        clip={clip}
        target={target}
        info={info}
        notes={notes}
        run={run}
        erase={erase}
      >
        {at !== null && track.strip.armed && (
          <RecordNotes
            view={view}
            track={track}
            at={at}
            label="重ねて録る"
            noteGrid={noteGrid}
            takes={takes}
            run={run}
          />
        )}
        <EnvelopePick view={view} track={track} clip={clip} shown={lane?.key ?? null} show={lanes.show} />
        <OpButton
          operation="roll_octave"
          aria-label="表示を 1 オクターブ下げる"
          onClick={() => {
            onShiftOctave(-1);
          }}
        >
          ▼ Oct
        </OpButton>
        <OpButton
          operation="roll_octave"
          aria-label="表示を 1 オクターブ上げる"
          onClick={() => {
            onShiftOctave(1);
          }}
        >
          ▲ Oct
        </OpButton>
      </ClipBar>
      {lane && <EnvelopeLane key={lane.key} view={view} track={track} clip={clip} lane={lane} run={run} />}
    </>
  );
}
