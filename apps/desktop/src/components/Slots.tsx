import type { Carrying } from "../hooks/useCarrying";
import { useSlotHand } from "../hooks/useSlotHand";
import type { Action } from "../logic/action";
import { hasClips, clipsOf } from "../logic/clips";
import type { Feed } from "../logic/routing";
import { slotLook } from "../logic/slotLook";
import { slotsOf, type Slot } from "../logic/slots";
import type { Scene, SlotState, Track, View } from "../types";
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

/** 1 トラックのクリップのスロット。リターンとグループなら、スロットの代わりに、ここへ来る音。中身がまだ分からなければ、押せるものは出さない。 */
export function Slots({ view, track, scenes, feeds, active, moving, selected, carrying, run, select }: Props) {
  const slots = slotsOf(track, scenes);
  const hand = useSlotHand({ track, slots, active, carrying, run, select });
  const around = { view, track, active, moving, selected, carrying };
  return (
    <div className="slots">
      {!hasClips(track) && <Feeds bus={track} feeds={feeds} />}
      {hasClips(track) && clipsOf(track) === null && <span className="dim">読んでいます</span>}
      {slots.map((slot) => (
        <SlotButton key={slot.scene.id} look={slotLook(around, slot)} hand={hand} hold={carrying.handlers} />
      ))}
    </div>
  );
}
