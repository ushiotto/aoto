import { useOverdubbed, type OverdubFeed } from "../hooks/useOverdubbed";
import { isVisible, noteBox } from "../logic/rollMath";
import type { Clip, View } from "../types";

interface Props {
  view: View;
  clip: Clip;
  lowest: number;
  overdub: OverdubFeed;
}

/** 重ねて録っていて、弾き終えたノート。終えるまでは文書にないので、選べず、動かせない。増えたとき、ここだけが描き直される。 */
export function OverdubbedNotes({ view, clip, lowest, overdub }: Props) {
  const notes = useOverdubbed(overdub, view, clip.id);
  return notes.map(({ name, note }) =>
    isVisible(note.pitch, lowest) ? (
      <div key={name} className="note overdubbed" aria-hidden="true" style={noteBox(note, clip.length_beats, lowest)} />
    ) : null,
  );
}
