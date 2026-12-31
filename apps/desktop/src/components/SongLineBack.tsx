import { usePlayhead } from "../hooks/usePlayhead";
import { NAMED } from "../logic/songBlocks";
import { whyResting, type LineView } from "../logic/songLine";
import { marksIn, spansIn } from "../logic/songSight";
import { shareAt, type Sight } from "../logic/window";
import type { Project, View } from "../types";
import { meterOf } from "../logic/timed";

interface Props {
  seen: Sight;
  width: number;
  project: Pick<Project, "transport">;
  /** 配置のあるところ。 */
  bands: readonly Sight[];
}

/** 線のうしろ: 上の目盛りと同じところの縦線と、トラックの配置のあるところの帯。 */
export function SongLineBack({ seen, width, project, bands }: Props) {
  return (
    <div className="song-line-back" aria-hidden="true">
      {spansIn(seen, width, bands, NAMED).map((band) => (
        <span key={band.left} className="song-line-band" style={band} />
      ))}
      {marksIn(seen, width, meterOf(project)).map(({ beat, bar }) => (
        <span
          key={beat}
          className={bar === null ? "song-line-beat" : "song-line-bar"}
          style={{ left: shareAt(seen, beat) * width }}
        />
      ))}
    </div>
  );
}

/** 線がいま値を動かしていなければ、そのわけ。動いているあいだ、文が替わったときだけ描き直される。 */
export function SongLineWhy({ view, shown }: { view: View; shown: LineView }) {
  const why = usePlayhead(view, ({ beats }) => whyResting(view, shown, beats) ?? "");
  return (
    <output className="lane-note fit" title={why || undefined}>
      {why}
    </output>
  );
}
