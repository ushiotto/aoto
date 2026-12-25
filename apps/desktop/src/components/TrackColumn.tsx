import { useRef } from "react";
import { tooltipOf } from "../logic/keyHelp";
import { clipTitle, phaseOf, slotClasses } from "../logic/launch";
import { clipClick, creatable, createClip, isSelected, ROLE_NAMES, slotsOf, type Slot } from "../logic/slots";
import type { MeterFeed } from "../hooks/useMeters";
import type { Scene, SceneId, SlotPhase, SlotState, Track, TrackId } from "../types";
import { TrackHead } from "./TrackHead";
import { TrackStrip } from "./TrackStrip";
import type { Action } from "../logic/action";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  scenes: Scene[];
  /** 表示するトラック番号 (1 始まり)。対象を指すのには使わない (ID で指す)。 */
  number: number;
  /** このトラックを消すと一緒に消える、グループの中身の数。 */
  members: number;
  /** このトラックの、止まっていないスロット */
  active: SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない */
  moving: boolean;
  selected: Slot | null;
  meters: MeterFeed;
  /** このトラックのデバイスチェーンの欄が開いているか。 */
  chained: boolean;
  run: (action: Action) => void;
  select: (at: Slot) => void;
  showChain: (track: TrackId | null) => void;
}

/** 状態の印と、読み上げと説明に足す言葉。 */
const PHASES: Readonly<Record<SlotPhase, { mark: string; words: string }>> = {
  queued: { mark: "◷", words: "次の境界で始まる" },
  playing: { mark: "▶", words: "再生中" },
  stopping: { mark: "■", words: "次の境界で止まる" },
};

/** 空のスロットの説明。止めるのは 1 度押すだけ、作るのはダブルクリックかキー (同じ押し方にしない)。 */
const emptyTitle = (active: readonly SlotState[]) =>
  active.length > 0 ? "クリックで停止 (次の境界で。もう一度でいますぐ)" : tooltipOf("clip_create");

/** 1 トラックの列: 名前、クリップのスロット、音作り、ミキサー。 */
export function TrackColumn(props: Props) {
  const { track, scenes, number, members, active, moving, selected, meters, chained, run, select, showChain } = props;
  /** 1 打めから何も鳴っていなかった、空のスロット。 */
  const idle = useRef<SceneId | null>(null);
  return (
    <section className="column">
      <TrackHead key={track.name} track={track} number={number} members={members} run={run} />
      <div className="slots">
        {track.role !== "track" && <span className="dim">{ROLE_NAMES[track.role]}</span>}
        {slotsOf(track, scenes).map((slot) => {
          const { scene, clip } = slot;
          const phase = phaseOf(active, clip);
          const state = `${slotClasses(active, clip)}${phase !== null && moving ? " moving" : ""}`;
          const words = phase === null ? "" : PHASES[phase].words;
          const selectedHere = isSelected(selected, track, scene);
          return (
            <OpButton
              operation="slot_click"
              key={scene.id}
              className={`clip${clip ? "" : " empty"}${state}${selectedHere ? " selected" : ""}`}
              aria-label={`${track.name} シーン${slot.number} ${clip?.name ?? "空"}`}
              title={clip ? clipTitle(track, clip, words) : emptyTitle(active)}
              onClick={({ detail }) => {
                idle.current = creatable(idle.current, slot, active, detail);
                const click = clipClick(track, slot, active);
                if (click?.select === true) select({ track: track.id, scene: scene.id });
                if (click) run(click.command);
              }}
              onDoubleClick={() => {
                if (idle.current !== scene.id) return;
                select({ track: track.id, scene: scene.id });
                run(createClip({ track: track.id, scene: scene.id }));
              }}
            >
              {clip && <span aria-hidden="true">{phase === null ? "▶" : PHASES[phase].mark}</span>}
              {clip && <span className="fit">{clip.name}</span>}
              {clip?.launch.follow && <span aria-hidden="true">»</span>}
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
