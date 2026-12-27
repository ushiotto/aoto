import { useEffect, useEffectEvent, useSyncExternalStore } from "react";
import { MAP_ATTRIBUTE } from "../logic/mapTargets";
import { createPicking, endedText, type Picker, type Picking } from "../logic/picking";

/** 窓に 1 つ: 押したものを横取りするのは、いつも 1 か所だけ。 */
const PICKING = createPicking();

interface Pick {
  who: Picker;
  active: boolean;
  /** 選べる部品の名前。null なら、割り当てられる部品のすべて。 */
  names: Picking["names"];
  pick: (name: string) => void;
  /** 終える (もう片方が始まったときにも呼ぶ)。 */
  stop: () => void;
}

/**
 * 名前のある部品 (`data-map`) を押したら、部品には届けず、その名前を渡す。選べない部品は、いつもどおり動く
 * (デバイスチェーンを開いて、中のつまみを選べる)。`active` のあいだ、選べる部品に印を付ける (src/styles.css)。
 * 戻り値は、始めたために終わったもののことわり (なければ空)。
 */
export function usePick({ who, active, names, pick, stop }: Pick): string {
  const press = useEffectEvent((e: Event) => {
    const element = e.target instanceof Element ? e.target.closest(`[${MAP_ATTRIBUTE}]`) : null;
    const name = element?.getAttribute(MAP_ATTRIBUTE) ?? null;
    if (name === null || (names !== null && !names.has(name))) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.type === "click") pick(name);
  });
  const end = useEffectEvent(stop);
  const offered = names === null ? null : Array.from(names).join(" ");
  useEffect(() => {
    if (!active) return () => {};
    // 押しはじめをつかむ部品 (つまみ、選択欄) より先に受け取る。選ぶのは `click` (キーボードの Enter / Space でも来る)。
    const early = { capture: true };
    window.addEventListener("pointerdown", press, early);
    window.addEventListener("mousedown", press, early);
    window.addEventListener("click", press, early);
    window.addEventListener("dblclick", press, early);
    const over = PICKING.begin(who, new Set(), () => {
      end();
    });
    if (who === "midi") document.body.classList.add("mapping");
    return () => {
      window.removeEventListener("pointerdown", press, early);
      window.removeEventListener("mousedown", press, early);
      window.removeEventListener("click", press, early);
      window.removeEventListener("dblclick", press, early);
      over();
      if (who === "midi") document.body.classList.remove("mapping");
    };
  }, [active, who]);
  useEffect(() => {
    if (active) PICKING.offer(who, offered === null ? null : new Set(offered.split(" ")));
  }, [active, who, offered]);
  return endedText(useSyncExternalStore(PICKING.subscribe, PICKING.now), who);
}

/** 部品 `name` を、いま LFO の先として選べるか。 */
export const usePickable = (name: string | undefined): boolean =>
  useSyncExternalStore(PICKING.subscribe, () => {
    const now = PICKING.now();
    return name !== undefined && now?.who === "lfo" && now.names?.has(name) === true;
  });
