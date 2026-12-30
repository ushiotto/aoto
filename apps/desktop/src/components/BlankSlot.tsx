import type { MidiImportActions } from "../hooks/useMidiImport";
import { keyArea } from "../logic/keyFocus";
import type { SlotView } from "../logic/slots";
import type { Track, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  track: Track;
  slot: SlotView;
  midi: Pick<MidiImportActions, "ask">;
}

/** 選んだ、ノートのトラックの空のスロット: MIDI ファイルのトラックを選んで、クリップにする。 */
export function BlankSlot({ view, track, slot, midi }: Props) {
  return (
    <section
      className="roll"
      tabIndex={-1}
      aria-label={`${track.name} シーン${slot.number} に置くノート`}
      {...keyArea("clip")}
    >
      <div className="roll-bar">
        <strong className="fit">
          {track.name} › シーン {slot.number}
        </strong>
        <span className="dim fit">空のスロット。止まっているときにダブルクリックすると、空のクリップを作ります</span>
        <div className="spacer" />
        <OpButton
          operation="midi_file_open"
          title="MIDI ファイルを選び、その中のトラック 1 つを、このスロットに置く"
          onClick={() => {
            midi.ask({ track: track.id, scene: slot.scene.id }, view);
          }}
        >
          MIDI ファイル…
        </OpButton>
      </div>
    </section>
  );
}
