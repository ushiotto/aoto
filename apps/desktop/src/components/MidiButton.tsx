import type { AssetActions } from "../hooks/useAssets";
import type { MidiImportActions } from "../hooks/useMidiImport";
import { firstBlank, noBlank } from "../logic/midiAim";
import type { Chosen } from "../logic/slots";
import type { View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  selected: Chosen | null;
  midi: Pick<MidiImportActions, "ask">;
  assets: Pick<AssetActions, "refuse">;
}

/** MIDI ファイルを選ぶボタン (音を探す欄)。スロットを選んでいなくても、マウスだけで届く。置けるスロットがなければ、わけを言う。 */
export function MidiButton({ view, selected, midi, assets }: Props) {
  const at = firstBlank(view.project, selected);
  return (
    <OpButton
      operation="midi_file_open"
      className="assets-open"
      aria-disabled={at === null ? true : undefined}
      title={at === null ? noBlank(view.project) : "MIDI ファイルを選び、その中のトラック 1 つを、空のスロットに置く"}
      onClick={() => {
        if (at === null) assets.refuse(noBlank(view.project));
        else midi.ask(at, view);
      }}
    >
      MIDI ファイル…
    </OpButton>
  );
}
