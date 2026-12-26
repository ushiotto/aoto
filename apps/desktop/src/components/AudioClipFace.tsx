import { clipSoundNote } from "../logic/clipSoundNote";
import { clipSoundText, type SoundClip } from "../logic/clips";
import { keyArea } from "../logic/keyFocus";
import type { Track, View } from "../types";
import type { Action } from "../logic/action";
import { ClipBar } from "./ClipBar";

interface Props {
  view: View;
  track: Track;
  clip: SoundClip;
  run: (action: Action) => void;
}

/** 開いているオーディオクリップ: 音声ファイルと、その状態、起動の設定。区間やループの値は、CLI で変える (src/cliOnly.ts)。 */
export function AudioClipFace({ view, track, clip, run }: Props) {
  return (
    <section className="roll" tabIndex={-1} {...keyArea("roll")}>
      <ClipBar
        track={track}
        clip={clip}
        target={{ track: track.id, clip: clip.id }}
        info={clipSoundText(view.project, clip)}
        run={run}
      />
      <output className="roll-empty dim">{clipSoundNote(view, clip)}</output>
    </section>
  );
}
