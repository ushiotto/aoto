import { clipClick, type ClipAt } from "../logic/session";
import type { ClipId, Command, Track } from "../types";
import { TrackHead } from "./TrackHead";
import { TrackStrip } from "./TrackStrip";

interface Props {
  track: Track;
  /** トラック番号 (1 始まり) */
  number: number;
  /** このトラックが鳴らしているクリップ。止まっていれば null */
  playing: ClipId | null;
  selected: ClipAt | null;
  run: (command: Command) => void;
  select: (at: ClipAt) => void;
}

/** 1 トラックの列: 名前、クリップのスロット、音作り。 */
export function TrackColumn({ track, number, playing, selected, run, select }: Props) {
  return (
    <section className="column">
      <TrackHead key={track.name} track={track} number={number} run={run} />
      <div className="slots">
        {track.clips.map((clip, si) => {
          const at = { track: number, scene: si + 1 };
          const isPlaying = playing !== null && clip?.id === playing;
          const isSelected = selected?.track === at.track && selected.scene === at.scene;
          return (
            <button
              key={si}
              className={`clip${clip ? "" : " empty"}${isPlaying ? " playing" : ""}${isSelected ? " selected" : ""}`}
              aria-label={`${track.name} シーン${at.scene} ${clip?.name ?? "空"}`}
              title={clip ? `${clip.name} — クリックで再生して開く` : "クリックで停止。停止中なら新しいクリップを作る"}
              onClick={() => {
                const click = clipClick(track, at, playing);
                if (click.select) select(at);
                run(click.command);
              }}
            >
              {clip && <span aria-hidden="true">▶</span>}
              {clip && <span className="fit">{clip.name}</span>}
            </button>
          );
        })}
      </div>
      <TrackStrip track={track} number={number} run={run} />
    </section>
  );
}
