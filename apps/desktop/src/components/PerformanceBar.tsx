import { useClipsSoFar, type PerformedFeed } from "../hooks/usePerformed";
import type { Performing } from "../hooks/usePerforming";
import type { Action } from "../logic/action";
import { tooltipOf } from "../logic/keyHelp";
import { isUndoable, performedText, progressText } from "../logic/performing";
import { returnAll } from "../logic/songSource";
import { UNDO } from "../logic/trackCommands";
import type { SongRecording, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  /** 片づけた結果。 */
  putAway: readonly string[];
  performing: Pick<Performing, "putAway" | "drop">;
  performed: PerformedFeed;
  run: (action: Action) => void;
}

/** 演奏を曲に録っているあいだは、その進み。終わったら、結果の帯: 何が並んだか、頼まずに終わったなら、その理由。片づけるまで出す。 */
export function PerformanceBar(props: Props) {
  const { song_recording: live } = props.view;
  return live === undefined ? <Result {...props} /> : <Progress {...props} live={live} />;
}

function Progress({ live, view, performing, performed }: Props & { live: SongRecording }) {
  const clips = useClipsSoFar(performed, view);
  return (
    <section className="recording-bar live" aria-label="演奏の録音">
      <output className="recording-said">
        <span className="recording-title">曲に録る</span>
        <span className="recording-notes">{progressText(live, clips, view.project.transport.time_signature)}</span>
      </output>
      {live.began !== undefined && (
        <OpButton
          operation="song_record_cancel"
          title={tooltipOf("song_record_cancel")}
          onClick={() => {
            performing.drop(view, live);
          }}
        >
          捨てる
        </OpButton>
      )}
    </section>
  );
}

function Result({ view, putAway, performing, run }: Props) {
  const { song_recorded: result, playhead } = view;
  const text = performedText(view, putAway);
  if (text === null || result === undefined) return null;
  return (
    <section className={`recording-bar ${text.look}`} aria-label={text.label}>
      <output className="recording-said">
        <span className="recording-title">{text.title}</span>
        <span className="recording-notes">{text.detail}</span>
      </output>
      {isUndoable(view) && (
        <OpButton
          operation="undo"
          title="並べる前の曲に戻す"
          onClick={() => {
            run(UNDO);
            performing.putAway(result);
          }}
        >
          取り消す
        </OpButton>
      )}
      {result.changed && (playhead.sources ?? []).length > 0 && (
        <OpButton
          operation="song_return"
          title="演奏したトラックは、起動したもののまま。すべてのトラックを、次の境界で、曲に戻す"
          onClick={() => {
            run(returnAll(false));
          }}
        >
          曲を聞く
        </OpButton>
      )}
      <OpButton
        operation="result_close"
        aria-label="演奏の結果を片づける"
        title={tooltipOf("result_close")}
        onClick={() => {
          performing.putAway(result);
        }}
      >
        ×
      </OpButton>
    </section>
  );
}
