import type { MidiExportActions } from "../hooks/useMidiExport";
import { fileName } from "../logic/cli";
import { takesNotes } from "../logic/clips";
import { refs } from "../logic/rollDrag";
import { openClip, type Chosen } from "../logic/slots";
import type { View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  /** 開いているクリップを、書き出すものの候補にする。 */
  selected: Chosen | null;
  midi: MidiExportActions;
}

/** 音ではなくノートを、MIDI ファイルに書くボタン: 開いているクリップと、曲。押すと、保存先を尋ねる。 */
export function ExportMidi({ view, selected, midi: { start, problem } }: Props) {
  const open = openClip(view.project, selected);
  const own = open !== null && takesNotes(open.track) ? open : null;
  const song = fileName(view.path ?? "untitled").replace(/\.aoto$/u, "");
  return (
    <>
      <div className="export-row">
        <span className="dim">MIDI</span>
        {own !== null && (
          <OpButton
            operation="midi_export_clip"
            title={`${own.track.name} › ${own.clip.name} のノートを、MIDI ファイルに書く`}
            onClick={() => {
              start({ type: "clip", ...refs({ track: own.track.id, clip: own.clip.id }) }, own.clip.name, view);
            }}
          >
            開いているクリップのノート…
          </OpButton>
        )}
        <OpButton
          operation="midi_export_song"
          title="曲に並べたノートを、トラックごとに分けて、1 つの MIDI ファイルに書く"
          onClick={() => {
            start({ type: "song" }, song, view);
          }}
        >
          曲のノート…
        </OpButton>
      </div>
      {problem !== null && (
        <p className="error" role="alert">
          {problem}
        </p>
      )}
    </>
  );
}
