import { phaseOf, slotClasses } from "../logic/launch";
import { clipClick, isSelected, slotsOf, type Slot } from "../logic/slots";
import type { MeterFeed } from "../hooks/useMeters";
import type { Scene, SlotPhase, SlotState, Track } from "../types";
import { TrackHead } from "./TrackHead";
import { TrackStrip } from "./TrackStrip";
import type { Action } from "../logic/action";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  scenes: Scene[];
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  /** このトラックの、止まっていないスロット */
  active: SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない */
  moving: boolean;
  selected: Slot | null;
  meters: MeterFeed;
  run: (action: Action) => void;
  select: (at: Slot) => void;
}

/** 状態の印と、読み上げと説明に足す言葉。 */
const PHASES: Readonly<Record<SlotPhase, { mark: string; words: string }>> = {
  queued: { mark: "◷", words: "次の境界で始まる" },
  playing: { mark: "▶", words: "再生中" },
  stopping: { mark: "■", words: "次の境界で止まる" },
};

/** 1 トラックの列: 名前、クリップのスロット、音作り、ミキサー。 */
export function TrackColumn({ track, scenes, number, active, moving, selected, meters, run, select }: Props) {
  return (
    <section className="column">
      <TrackHead key={track.name} track={track} number={number} run={run} />
      <div className="slots">
        {slotsOf(track, scenes).map((slot) => {
          const { scene, clip } = slot;
          const phase = phaseOf(active, clip);
          const state = `${slotClasses(active, clip)}${phase !== null && moving ? " moving" : ""}`;
          const words = phase === null ? "" : `${PHASES[phase].words} — `;
          const selectedHere = isSelected(selected, track, scene);
          return (
            <OpButton
              operation="slot_click"
              key={scene.id}
              className={`clip${clip ? "" : " empty"}${state}${selectedHere ? " selected" : ""}`}
              aria-label={`${track.name} シーン${slot.number} ${clip?.name ?? "空"}`}
              title={
                clip
                  ? `${clip.name} — ${words}クリックで起動して開く`
                  : "クリックで停止 (次の境界で。もう一度でいますぐ)。停止中なら新しいクリップを作る"
              }
              onClick={() => {
                const click = clipClick(track, slot, active);
                if (click.select) select({ track: track.id, scene: scene.id });
                run(click.command);
              }}
            >
              {clip && <span aria-hidden="true">{phase === null ? "▶" : PHASES[phase].mark}</span>}
              {clip && <span className="fit">{clip.name}</span>}
            </OpButton>
          );
        })}
      </div>
      <TrackStrip track={track} meters={meters} run={run} />
    </section>
  );
}
