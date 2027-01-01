import type { MidiSourceActions } from "../hooks/useMidiSource";
import { usePlaceNow } from "../hooks/usePlayhead";
import { pickedPlace, placeOptions, tempoNotes, whyNoTempos } from "../logic/midiTempos";
import type { MidiTempos as Changes, View } from "../types";
import { Pick as Field } from "./Pick";

interface Props {
  view: View;
  changes: Changes;
  midi: Pick<MidiSourceActions, "choice" | "choose">;
}

/** ファイルの途中のテンポの変化を、曲に置くか、どこからか。選ぶと、何が変わるかを、置く前に言う。 */
export function MidiTempos({ view, changes, midi: { choice, choose } }: Props) {
  const placeNow = usePlaceNow(view);
  const why = whyNoTempos(changes);
  const { project } = view;
  return (
    <>
      <div className="export-row">
        <Field
          label="途中のテンポの変化"
          {...placeOptions(project, choice.tempos)}
          locked={why === null ? null : "入れられません"}
          onPick={(value) => {
            choose({ tempos: pickedPlace(value, project, placeNow().beats) });
          }}
        />
      </div>
      {why !== null && <p>{why}</p>}
      {choice.tempos !== null && (
        <ul className="midi-tempos" aria-label="テンポを置くと">
          {tempoNotes(project, changes, choice.tempos).map((note) => (
            <li key={note}>{note}</li>
          ))}
        </ul>
      )}
    </>
  );
}
