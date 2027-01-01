import { memo } from "react";
import { useKeyNames } from "../hooks/useKeys";
import type { HoldHandlers } from "../hooks/usePointerHold";
import { useRevealed } from "../hooks/useRevealed";
import type { SlotHand } from "../hooks/useSlotHand";
import { mapSlot } from "../logic/mapTargets";
import { sameLook, type SlotLook } from "../logic/slotLook";
import { slotAttribute } from "../logic/slots";
import { OpButton } from "./OpButton";
import { SlotWave } from "./SlotWave";

interface Props {
  look: SlotLook;
  hand: SlotHand;
  /** ドラッグの続き。いつも同じもの (src/hooks/usePointerHold.ts)。 */
  hold: HoldHandlers;
}

/** スロット 1 つ: 状態、名前、オーディオクリップなら鳴らす区間の波形。見た目が変わったときだけ描き直す。 */
export const SlotButton = memo(
  function SlotButton({ look, hand, hold }: Props) {
    const { track, scene, name, mark, landing, sound } = look;
    const { tooltipOf } = useKeyNames();
    return (
      <OpButton
        ref={useRevealed<HTMLButtonElement>(look.selected)}
        operation="slot_click"
        {...mapSlot(track, scene)}
        {...slotAttribute({ track, scene })}
        className={look.classes}
        aria-label={look.label}
        title={look.title ?? tooltipOf("clip_create")}
        {...hold}
        onPointerDown={(e) => {
          hand.begin(e, scene);
        }}
        onClick={({ detail }) => {
          hand.click(scene, detail);
        }}
        onDoubleClick={() => {
          hand.doubleClick(scene);
        }}
      >
        {sound && <SlotWave {...sound} />}
        {look.recording && <span aria-hidden="true">●</span>}
        {name !== null && <span aria-hidden="true">{look.sign}</span>}
        {name !== null && <span className="fit">{name}</span>}
        {landing !== null && <span className="fit">{landing}</span>}
        {mark === "refused" && <span aria-hidden="true">×</span>}
        {look.follows && <span aria-hidden="true">»</span>}
      </OpButton>
    );
  },
  (before, after) => before.hand === after.hand && before.hold === after.hold && sameLook(before.look, after.look),
);
