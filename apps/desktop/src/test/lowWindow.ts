// 窓の高さ (jsdom には matchMedia が無い)。どのテストも、高い窓から始まる (src/test/setup.ts)。
type Changed = () => void;
const listeners = new Set<Changed>();
let low = false;

export const lowWindow = {
  /** `matchMedia` の代わり。聞かれるのは、低い窓かどうかだけ。 */
  query: () => ({
    get matches() {
      return low;
    },
    addEventListener: (_type: "change", changed: Changed) => listeners.add(changed),
    removeEventListener: (_type: "change", changed: Changed) => listeners.delete(changed),
  }),
  /** 窓の高さを変える。 */
  set(next: boolean): void {
    low = next;
    for (const changed of listeners) changed();
  },
};
