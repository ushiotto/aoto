import { useLongTempo } from "../hooks/useLongTempo";
import type { SoundClip } from "../logic/clips";
import { jobOf, longDetail, longText, NO_WARP } from "../logic/longTempo";
import type { WarpAt } from "../logic/warpCommands";
import type { View } from "../types";
import { JobProgress } from "./JobProgress";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  at: WarpAt;
  clip: SoundClip;
}

/** メモリに入らない音の、テンポを聞くボタンと、進み具合と、答え。ファイルを長く読むので、押すまで始めない。 */
export function LongTempo({ view, at, clip }: Props) {
  const { told, reading, start, stop } = useLongTempo(view, at, clip);
  if (told.state === "asking") {
    if (told.job === null) return <span className="dim fit">聞きはじめています…</span>;
    return <JobProgress job={jobOf(told.job, reading)} cancel={stop} />;
  }
  if (told.state === "told") {
    return (
      <>
        <output className="dim fit" title={longDetail(told.tempo)}>
          {longText(told.tempo)}
        </output>
        <span className="dim fit" title={NO_WARP}>
          {NO_WARP}
        </span>
      </>
    );
  }
  return (
    <>
      {told.state === "failed" && (
        <output className="error fit" title={told.full}>
          {told.text}
        </output>
      )}
      <OpButton
        operation="tempo_hear"
        title="長い音なので、押したときだけ、ファイルを読んでテンポを聞く (4 時間まで。途中でやめられる)"
        onClick={start}
      >
        テンポを聞く
      </OpButton>
    </>
  );
}
