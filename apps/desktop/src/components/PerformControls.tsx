import { useClipsSoFar, type PerformedFeed } from "../hooks/usePerformed";
import type { Performing } from "../hooks/usePerforming";
import { tooltipOf } from "../logic/keyHelp";
import { progressText, whyNotPerforming } from "../logic/performing";
import type { SongRecording, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  performing: Performing;
  performed: PerformedFeed;
}

/** 演奏を曲に録るボタン。録っているあいだは、押すと終えて並べ、横に進みと「捨てる」が出る。 */
export function PerformControls({ view, performing, performed }: Props) {
  const { song_recording: live } = view;
  const why = whyNotPerforming(view);
  // 始めるのも終えるのも、同じ場所の同じボタン: 押しても、フォーカスは動かない。
  return (
    <>
      <OpButton
        operation={live === undefined ? "song_record_start" : "song_record_stop"}
        className={live === undefined ? undefined : "performing"}
        aria-pressed={live !== undefined}
        disabled={why !== null}
        title={why ?? tooltipOf(live === undefined ? "song_record_start" : "song_record_stop")}
        onClick={() => {
          if (live === undefined) performing.start(view);
          else performing.stop(view, live);
        }}
      >
        曲に録る
      </OpButton>
      {live !== undefined && <Progress live={live} view={view} performing={performing} performed={performed} />}
    </>
  );
}

function Progress({ live, view, performing, performed }: Props & { live: SongRecording }) {
  const clips = useClipsSoFar(performed, view);
  return (
    <>
      <output className="performing-said fit">
        {progressText(live, clips, view.project.transport.time_signature)}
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
    </>
  );
}
