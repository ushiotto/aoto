import { usePerformedTrack, type PerformedFeed } from "../hooks/usePerformed";
import { usePlayhead } from "../hooks/usePlayhead";
import { drawnUntil } from "../logic/performProgress";
import { grownFrom, grownWidth, performedBlocks, performedName } from "../logic/performed";
import type { Sight } from "../logic/window";
import type { ClipId, PerformedNow, Track, View } from "../types";

interface Props {
  view: View;
  track: Track;
  performed: PerformedFeed;
  seen: Sight;
  width: number;
}

/**
 * 録っている演奏の、この行に並ぶことになるもの: 起動したクリップは枠、止めていたところは斜線。下にある配置は隠れる (終えると切られる)。
 * まだ曲にはないので、選べず、掴めない。録っていなければ、何も描かない。
 */
export function SongPerformed({ view, track, performed, seen, width }: Props) {
  const own = usePerformedTrack(performed, view, track.id);
  if (own === null) return null;
  const nameOf = (clip: ClipId | null) => performedName(view.project, track.id, clip);
  return (
    <div className="song-performed" aria-hidden="true">
      {performedBlocks(own.spans, { seen, width }, nameOf).map(({ left, width: wide, name, rest }) => (
        <span
          key={`${left} ${String(rest)}`}
          className={`performed-span fit${rest ? " rest" : ""}`}
          style={{ left, width: wide }}
        >
          {name}
        </span>
      ))}
      {own.now && <Growing now={own.now} name={nameOf(own.now.clip)} view={view} seen={seen} width={width} />}
    </div>
  );
}

/** 鳴り続けているもの。再生位置まで延びる: 動いているあいだ、ここだけが描き直される。 */
function Growing({
  now: { start, clip },
  name,
  view,
  seen,
  width,
}: Pick<Props, "view" | "seen" | "width"> & { now: PerformedNow; name: string }) {
  const punch = view.song_recording?.punch;
  const wide = usePlayhead(view, ({ beats }) => grownWidth(seen, width, start, drawnUntil(punch, beats)));
  if (wide === "") return null;
  return (
    <span
      className={`performed-span fit growing${clip === null ? " rest" : ""}`}
      style={{ left: grownFrom(seen, width, start), width: wide }}
    >
      {name}
    </span>
  );
}
