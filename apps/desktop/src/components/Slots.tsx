import { useRef } from "react";
import type { Carrying } from "../hooks/useCarrying";
import type { Action } from "../logic/action";
import { markOf } from "../logic/clipMoves";
import { hasClips } from "../logic/clips";
import type { Feed } from "../logic/routing";
import { creatable, isSelected, slotsOf, type Slot } from "../logic/slots";
import type { Scene, SceneId, SlotState, Track, View } from "../types";
import { Feeds } from "./Feeds";
import { SlotButton } from "./SlotButton";

interface Props {
  view: View;
  track: Track;
  scenes: Scene[];
  /** ここへ来る音 (リターンとグループだけ)。 */
  feeds: readonly Feed[];
  /** このトラックの、止まっていないスロット */
  active: SlotState[];
  /** 曲が動いているか。止まっているあいだは、待っているスロットを点滅させない */
  moving: boolean;
  selected: Slot | null;
  carrying: Carrying;
  run: (action: Action) => void;
  select: (at: Slot) => void;
}

/** 1 トラックのクリップのスロット。リターンとグループなら、スロットの代わりに、ここへ来る音。 */
export function Slots({ view, track, scenes, feeds, active, moving, selected, carrying, run, select }: Props) {
  /** 1 打めから何も鳴っていなかった、空のスロット。 */
  const idle = useRef<SceneId | null>(null);
  return (
    <div className="slots">
      {!hasClips(track) && <Feeds bus={track} feeds={feeds} />}
      {slotsOf(track, scenes).map((slot) => (
        <SlotButton
          key={slot.scene.id}
          view={view}
          track={track}
          slot={slot}
          active={active}
          moving={moving}
          selected={isSelected(selected, track, slot.scene)}
          carrying={carrying}
          mark={markOf(carrying.carry, track, slot.scene)}
          pressed={(detail) => {
            idle.current = creatable(idle.current, slot, active, detail);
          }}
          isIdle={() => idle.current === slot.scene.id}
          run={run}
          select={select}
        />
      ))}
    </div>
  );
}
