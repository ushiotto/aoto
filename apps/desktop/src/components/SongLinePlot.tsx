import type { LineDesk } from "../hooks/useSongLine";
import { useLaneDesk } from "../hooks/useLaneDesk";
import type { Lane } from "../logic/lane";
import { NO_LINES, type LineView } from "../logic/songLine";
import { LaneEdges } from "./LaneEdges";
import { LaneStage } from "./LaneStage";
import { LaneTools } from "./LaneTools";
import { SongLineBack, SongLineWhy } from "./SongLineBack";
import { SongLineHead } from "./SongLineHead";
import { SongPlayhead } from "./SongPlayhead";

interface Props extends LineDesk {
  shown: LineView;
  lane: Lane;
}

/** 点の届いた線: 見出し、絵、道具の帯。点の置き方・動かし方は、クリップの線と同じ。 */
export function SongLinePlot({ view, hand: { seen, width }, bands, run, showLine, shown, lane: known }: Props) {
  const { lane, hand, typing, clear } = useLaneDesk(known, run);
  const { time_signature: signature } = view.project.transport;
  return (
    <figure ref={typing.root}>
      <div className="song-line-body">
        <SongLineHead project={view.project} shown={shown} showLine={showLine} />
        <LaneEdges lane={lane} />
        <div className="song-line-stage" style={{ width }}>
          <LaneStage
            lane={lane}
            hand={hand}
            back={<SongLineBack seen={seen} width={width} signature={signature} bands={bands} />}
          >
            <SongPlayhead view={view} seen={seen} width={width} />
          </LaneStage>
        </div>
      </div>
      <LaneTools lane={lane} hand={hand} typing={typing} clear={clear} run={run}>
        {lane.points.length === 0 ? (
          <span className="lane-note fit">{NO_LINES}</span>
        ) : (
          <SongLineWhy view={view} shown={shown} />
        )}
      </LaneTools>
    </figure>
  );
}
