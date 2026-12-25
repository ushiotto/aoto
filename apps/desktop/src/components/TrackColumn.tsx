import { clipClick, isSelected, slotsOf, type Slot } from "../logic/slots";
import type { MeterFeed } from "../hooks/useMeters";
import type { ClipId, Scene, Track, TrackId } from "../types";
import { TrackHead } from "./TrackHead";
import { TrackStrip } from "./TrackStrip";
import type { Action } from "../logic/action";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  scenes: Scene[];
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  /** このトラックが鳴らしているクリップ。止まっていれば null */
  playing: ClipId | null;
  selected: Slot | null;
  meters: MeterFeed;
  /** このトラックのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  select: (at: Slot) => void;
  showChain: (track: TrackId | null) => void;
}

/** 1 トラックの列: 名前、クリップのスロット、音作り、ミキサー。 */
export function TrackColumn(props: Props) {
  const { track, scenes, number, playing, selected, meters, chained, run, select, showChain } = props;
  return (
    <section className="column">
      <TrackHead key={track.name} track={track} number={number} run={run} />
      <div className="slots">
        {slotsOf(track, scenes).map((slot) => {
          const { scene, clip } = slot;
          const isPlaying = playing !== null && clip?.id === playing;
          const selectedHere = isSelected(selected, track, scene);
          return (
            <OpButton
              operation="slot_click"
              key={scene.id}
              className={`clip${clip ? "" : " empty"}${isPlaying ? " playing" : ""}${selectedHere ? " selected" : ""}`}
              aria-label={`${track.name} シーン${slot.number} ${clip?.name ?? "空"}`}
              title={clip ? `${clip.name} — クリックで再生して開く` : "クリックで停止。停止中なら新しいクリップを作る"}
              onClick={() => {
                const click = clipClick(track, slot, playing);
                if (click.select) select({ track: track.id, scene: scene.id });
                run(click.command);
              }}
            >
              {clip && <span aria-hidden="true">▶</span>}
              {clip && <span className="fit">{clip.name}</span>}
            </OpButton>
          );
        })}
      </div>
      <TrackStrip
        track={track}
        meters={meters}
        chained={chained}
        run={run}
        toggleChain={() => {
          showChain(chained ? null : track.id);
        }}
      />
    </section>
  );
}
