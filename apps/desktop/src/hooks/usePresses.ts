import { useEffect, useEffectEvent, useSyncExternalStore } from "react";
import type { ScreenTarget } from "../logic/mapTargets";
import { chosenTarget, MAP_ATTRIBUTE } from "../logic/mapTargets";
import { createPressInput } from "../logic/pressInput";
import { createPressOwner, mapOf, type Owning, type PartName, type Picker } from "../logic/pressOwner";
import type { DocumentId, View } from "../types";
import { useKeyTarget } from "./useKeyTarget";

/** 次に押したものの持ち主。窓に 1 つ。 */
export const PRESSES = createPressOwner();

/** 選んだものを受け取る口。 */
const CHOOSERS = new Map<Picker, (name: string) => void>();
export const PRESS_INPUT = createPressInput(PRESSES, (by, name) => {
  CHOOSERS.get(by)?.(name);
});

export const usePressOwner = (): Owning => useSyncExternalStore(PRESSES.subscribe, PRESSES.now);

/** 部品 `name` を、いま Map (LFO かマクロ) の先として選べるか。 */
export const usePickable = (name: string | undefined): boolean =>
  useSyncExternalStore(PRESSES.subscribe, () => {
    const { mode, names } = PRESSES.now();
    return name !== undefined && mapOf(mode) !== null && names.has(name);
  });

/** `by` が選ばれているあいだに押したものを受け取る。受け取る番でない部品は null (ラックは、いくつも並ぶ)。 */
export function useChooser(by: Picker | null, choose: (name: string) => void): void {
  const chosen = useEffectEvent(choose);
  useEffect(() => {
    if (by === null) return () => {};
    CHOOSERS.set(by, (name) => {
      chosen(name);
    });
    return () => {
      CHOOSERS.delete(by);
    };
  }, [by]);
}

/** 要素か、それを囲む部品の、割り当ての先としての名前。 */
export const partNameOf = (target: EventTarget | null): PartName =>
  (target instanceof Element ? target.closest(`[${MAP_ATTRIBUTE}]`)?.getAttribute(MAP_ATTRIBUTE) : null) ?? null;

interface Learning {
  learn: (target: ScreenTarget, document: DocumentId) => void;
  stopLearning: (whose: "own" | "any", document: DocumentId) => Promise<void>;
}

/**
 * 押したものを、押し下げたときの持ち主へ渡す、ただ 1 つのところ (キーは src/hooks/useKeyboard.ts から)。どの部品よりも先に受け取り、
 * 編集でなければ、部品には届けない。「やめる」(Escape) は、欄より先に、始めたものを終える。
 */
export function usePresses(view: View | null, { learn, stopLearning }: Learning): void {
  const { mode } = usePressOwner();
  const mapping = mode.kind === "midi";
  useChooser("midi", (name) => {
    const target = view && chosenTarget(view.project, name);
    if (target) learn(target, view.document);
  });
  const stopWaiting = useEffectEvent((whose: "own" | "any") =>
    view === null ? Promise.resolve() : stopLearning(whose, view.document),
  );
  useEffect(() => PRESSES.connect((whose) => stopWaiting(whose)), []);
  useEffect(() => {
    document.body.classList.toggle("mapping", mapping);
    return () => {
      document.body.classList.remove("mapping");
    };
  }, [mapping]);
  useKeyTarget(
    {
      cancel: () => {
        PRESSES.stop();
      },
    },
    { active: mode.kind !== "edit" && !(mode.kind === "ending" && mode.next === null), role: "drag" },
  );
  useEffect(() => {
    const takes = (type: string, name: PartName, pointed: boolean) => {
      if (type === "pointerdown") return PRESS_INPUT.pointerDown(name);
      if (type === "mousedown") return PRESS_INPUT.mouseDown(name);
      return type === "click" ? PRESS_INPUT.click(name, pointed) : PRESS_INPUT.doubleClick(name);
    };
    const press = (e: MouseEvent) => {
      if (!takes(e.type, partNameOf(e.target), e.detail > 0)) return;
      e.preventDefault();
      e.stopPropagation();
    };
    const early = { capture: true };
    window.addEventListener("pointerdown", press, early);
    window.addEventListener("mousedown", press, early);
    window.addEventListener("click", press, early);
    window.addEventListener("dblclick", press, early);
    return () => {
      window.removeEventListener("pointerdown", press, early);
      window.removeEventListener("mousedown", press, early);
      window.removeEventListener("click", press, early);
      window.removeEventListener("dblclick", press, early);
    };
  }, []);
}
