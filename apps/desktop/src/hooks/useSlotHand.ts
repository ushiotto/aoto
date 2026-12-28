import { useLayoutEffect, useRef, useState } from "react";
import type { Action } from "../logic/action";
import { clipClick, createClip, creatable, type Slot, type SlotView } from "../logic/slots";
import type { SceneId, SlotState, Track } from "../types";
import type { Carrying } from "./useCarrying";
import type { Pointer } from "./usePointerHold";

/** スロットを押したときに要る、いま画面に出ているもの。 */
interface Shown {
  track: Track;
  slots: readonly SlotView[];
  /** このトラックの、止まっていないスロット。 */
  active: readonly SlotState[];
  carrying: Pick<Carrying, "begin" | "wasDragged">;
  run: (action: Action) => void;
  select: (at: Slot) => void;
}

export interface SlotHand {
  begin: (e: Pointer, scene: SceneId) => void;
  /** `detail` は、続けて何度めのクリックか。 */
  click: (scene: SceneId, detail: number) => void;
  doubleClick: (scene: SceneId) => void;
}

/**
 * 1 トラックのスロットを押す・掴む。返すものは、いつも同じ: 見た目の変わらないスロットを描き直さずに済ませるため。押したときに使うのは、
 * 最後に描いた画面のもので、スロットを最後に描いたときのものではない (`run` は、見ていた表示を前提にして送る)。
 */
export function useSlotHand(shown: Shown): SlotHand {
  const now = useRef(shown);
  useLayoutEffect(() => {
    now.current = shown;
  });
  /** 1 打めから何も鳴っていなかった、空のスロット。 */
  const idle = useRef<SceneId | null>(null);
  const [hand] = useState((): SlotHand => {
    const slotAt = (scene: SceneId) => now.current.slots.find((slot) => slot.scene.id === scene);
    const at = (scene: SceneId): Slot => ({ track: now.current.track.id, scene });
    return {
      begin(e, scene) {
        now.current.carrying.begin(e, slotAt(scene)?.clip ?? null, at(scene));
      },
      click(scene, detail) {
        const { track, active, carrying, run, select } = now.current;
        const slot = slotAt(scene);
        // ドラッグを離したときのクリックでは、起動しない。
        if (carrying.wasDragged(detail) || slot === undefined) return;
        idle.current = creatable(idle.current, slot, active, detail);
        const click = clipClick(track, slot, active);
        if (click?.select === true) select(at(scene));
        if (click) run(click.command);
      },
      doubleClick(scene) {
        if (idle.current !== scene) return;
        now.current.select(at(scene));
        now.current.run(createClip(at(scene)));
      },
    };
  });
  return hand;
}
