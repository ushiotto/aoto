// 画面の部品を押して選ぶあいだ (MIDI の割り当て、LFO の先)。同じ押し方を取り合うので、どちらか 1 つだけ: 片方を始めたら、もう片方は終わる。
// React にも DOM にも依存しない。

export type Picker = "midi" | "lfo";

export interface Picking {
  who: Picker;
  /** 選べる部品の名前 (`data-map`)。null なら、名前のある部品のすべて。 */
  names: ReadonlySet<string> | null;
  /** これを始めたために終わった、もう片方。 */
  ended: Picker | null;
}

export interface PickingStore {
  now: () => Picking | null;
  subscribe: (changed: () => void) => () => void;
  /** 始める。もう片方が選んでいれば、その `stop` を呼んで終わらせる。戻り値を呼ぶと、終わる。 */
  begin: (who: Picker, names: Picking["names"], stop: () => void) => () => void;
  /** `who` の選べる部品が替わった。 */
  offer: (who: Picker, names: Picking["names"]) => void;
}

export function createPicking(): PickingStore {
  let now: { picking: Picking; stop: () => void } | null = null;
  const listeners = new Set<() => void>();
  const become = (next: typeof now) => {
    now = next;
    for (const listener of Array.from(listeners)) listener();
  };
  return {
    now: () => now?.picking ?? null,
    subscribe(changed) {
      listeners.add(changed);
      return () => {
        listeners.delete(changed);
      };
    },
    begin(who, names, stop) {
      const other = now;
      const own = { picking: { who, names, ended: other === null ? null : other.picking.who }, stop };
      become(own);
      other?.stop();
      return () => {
        if (now?.stop === stop) become(null);
      };
    },
    offer(who, names) {
      if (now?.picking.who === who) become({ ...now, picking: { ...now.picking, names } });
    },
  };
}

const ENDED: Readonly<Record<Picker, string>> = {
  midi: "MIDI の割り当ては終えた。",
  lfo: "LFO の Map は終えた。",
};
/** 始めたために終わったもののことわり。 */
export const endedText = (picking: Picking | null, who: Picker): string =>
  picking?.who === who && picking.ended !== null && picking.ended !== who ? ENDED[picking.ended] : "";
