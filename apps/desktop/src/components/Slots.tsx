import { useRef } from "react";
import type { Action } from "../logic/action";
import { hasClips, takesNotes } from "../logic/clips";
import { tooltipOf } from "../logic/keyHelp";
import { clipTitle, phaseOf, slotClasses } from "../logic/launch";
import type { Feed } from "../logic/routing";
import { clipClick, creatable, createClip, isSelected, slotsOf, type Slot } from "../logic/slots";
import type { Scene, SceneId, SlotPhase, SlotState, Track } from "../types";
import { Feeds } from "./Feeds";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  scenes: Scene[];
  /** ここへ来る音 (リターンとグループだけ)。 */
  feeds: readonly Feed[];
  /** このトラックの、止まっていないスロット */
  active: SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない */
  moving: boolean;
  selected: Slot | null;
  run: (action: Action) => void;
  select: (at: Slot) => void;
}

/** 状態の印と、読み上げと説明に足す言葉。 */
const PHASES: Readonly<Record<SlotPhase, { mark: string; words: string }>> = {
  queued: { mark: "◷", words: "次の境界で始まる" },
  playing: { mark: "▶", words: "再生中" },
  stopping: { mark: "■", words: "次の境界で止まる" },
};

/** 空のスロットの説明。止めるのは 1 度押すだけ、作るのはダブルクリックかキー (同じ押し方にしない)。 */
const emptyTitle = (track: Track, active: readonly SlotState[]) => {
  if (active.length > 0) return "クリックで停止 (次の境界で。もう一度でいますぐ)";
  return takesNotes(track)
    ? tooltipOf("clip_create")
    : "空のスロット (音声ファイルは、CLI の clip-set-audio で置けます)";
};

/** 1 トラックのクリップのスロット。リターンとグループなら、スロットの代わりに、ここへ来る音。 */
export function Slots({ track, scenes, feeds, active, moving, selected, run, select }: Props) {
  /** 1 打めから何も鳴っていなかった、空のスロット。 */
  const idle = useRef<SceneId | null>(null);
  return (
    <div className="slots">
      {!hasClips(track) && <Feeds bus={track} feeds={feeds} />}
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
            title={clip ? clipTitle(track, clip, words) : emptyTitle(track, active)}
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
  );
}
