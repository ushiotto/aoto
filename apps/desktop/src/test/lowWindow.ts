// 窓の高さと幅 (jsdom には matchMedia が無い)。どのテストも、高くて、右の欄が 1 つずつ出る幅の窓から始まる (src/test/setup.ts)。
import { WIDE_FROM } from "../logic/sides";

type Changed = () => void;
/** 聞いているものと、その問い。 */
const listeners = new Map<Changed, string>();
let low = false;
let width = WIDE_FROM - 1;

const answer = (query: string): boolean => {
  const from = /^\(min-width: (\d+)px\)$/u.exec(query)?.[1];
  if (from !== undefined) return width >= Number(from);
  if (query.startsWith("(max-height: ")) return low;
  throw new Error(`窓についての、知らない問いです: ${query} (src/test/lowWindow.ts)`);
};
const tell = () => {
  for (const changed of listeners.keys()) changed();
};

export const lowWindow = {
  /** はじめの窓に戻す。返すのは、画面を片づけたあとも聞いていた問い。 */
  reset(): string[] {
    const left = Array.from(listeners.values(), (query) => `matchMedia のリスナー (${query})`);
    listeners.clear();
    low = false;
    width = WIDE_FROM - 1;
    return left;
  },
  /** `matchMedia` の代わり。 */
  query: (query: string) => ({
    get matches() {
      return answer(query);
    },
    addEventListener: (_type: "change", changed: Changed) => listeners.set(changed, query),
    removeEventListener: (_type: "change", changed: Changed) => listeners.delete(changed),
  }),
  /** 窓の高さを変える。 */
  set(next: boolean): void {
    low = next;
    tell();
  },
  /** 窓の幅を、右の欄が 2 つ並ぶ、いちばん狭い幅か、それより 1 px 狭い幅に変える。 */
  widen(next: "wide" | "narrow"): void {
    width = next === "wide" ? WIDE_FROM : WIDE_FROM - 1;
    tell();
  },
};
