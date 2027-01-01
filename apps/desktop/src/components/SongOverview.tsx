import { useOverview } from "../hooks/useOverview";
import { useKeyNames } from "../hooks/useKeys";
import { usePlayhead } from "../hooks/usePlayhead";
import type { SongHand } from "../hooks/useSongHand";
import { useLowWindow } from "../hooks/useStripFold";
import { headAt, overviewOf } from "../logic/songOverview";
import type { View } from "../types";
import { SongOutline } from "./SongOutline";

interface Props {
  view: View;
  hand: SongHand;
}

/**
 * 曲の全体の帯: 曲の頭から終わりまでと、いま見ている範囲の枠。枠を引いて、見ているところを替える。目で見て、手で引くためのもの: 読み上げと
 * Tab には出ず、同じことはキーでもできる (`song_half_back` など)。低い窓では、行に場所をゆずって、出ない。
 */
export function SongOverview(props: Props) {
  return useLowWindow() ? null : <Strip {...props} />;
}

function Strip({ view, hand }: Props) {
  const { project } = view;
  const { seen, end, width } = hand;
  const { part, press, handlers } = useOverview(hand, view.document);
  const { tooltipOf } = useKeyNames();
  const { songs, loop, signatures, tempos, frame, isWhole } = overviewOf(project, seen, end, width);
  return (
    <div className="song-overview" aria-hidden="true">
      <span className="overview-name">全体</span>
      <div
        className={`overview-strip${part === null ? "" : ` pulling ${part}`}`}
        data-operation="song_overview"
        title={tooltipOf("song_overview")}
        style={{ width }}
        onPointerDown={press}
        {...handlers}
      >
        {loop && <span className={`overview-loop${project.transport.loop.enabled ? " on" : ""}`} style={loop} />}
        <svg width={width} height="28">
          <SongOutline songs={songs} whole={end} width={width} />
          <path className="overview-ticks" d={signatures} />
          <path className="overview-ticks tempo" d={tempos} />
        </svg>
        <span className={`overview-frame${isWhole ? " whole" : ""}`} style={frame} />
        <OverviewHead view={view} end={end} width={width} />
      </div>
    </div>
  );
}

/** 帯の上の再生位置。1 px 進むごとに、ここだけが描き直される。 */
function OverviewHead({ view, end, width }: { view: View; end: number; width: number }) {
  const left = usePlayhead(view, ({ beats }) => headAt(beats, end, width));
  return <span className="overview-head" style={{ left }} />;
}
