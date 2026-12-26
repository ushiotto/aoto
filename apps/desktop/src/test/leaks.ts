// 画面を片づけたあとに残ったもの: タイマー、窓と文書のリスナー、アプリからの知らせの購読。残ると、次のテストの画面に当たって、
// そちらを、ときどき落とす (#153)。だから、残したテストを、その場で落とす (src/test/setup.ts)。
//
// 数えるのは、画面のコード (src/ の、テストでないもの) がじかに始めたものだけ。偽の時計 (vi.useFakeTimers) のあいだのタイマーは、
import { vi } from "vitest";

// 時計を戻すと消えて、次のテストに当たらないので、数えない。

/** 残っているもの。中身は、何が残ったかと、始めた場所。 */
const left = new Map<unknown, string>();

/** 画面のコードが、包んだ関数をじかに呼んだところ (`src/hooks/useJobWatch.ts:14`)。ほかから呼ばれたなら null。 */
function callerInApp(): string | null {
  // 0 行めは Error、1 行めはここ、2 行めは包んだ関数、3 行めが呼んだところ。
  const caller = new Error("caller").stack?.split("\n")[3] ?? "";
  const found = /\/(?<file>src\/(?!test\/)[\w/]+\.tsx?)(?:\?[^:]*)?:(?<line>\d+)/u.exec(caller)?.groups;
  return found === undefined ? null : `${found["file"] ?? ""}:${found["line"] ?? ""}`;
}

function watchTimer(start: "setTimeout" | "setInterval", stop: "clearTimeout" | "clearInterval"): void {
  const { [start]: begin, [stop]: end } = globalThis;
  vi.stubGlobal(start, (run: () => void, ms?: number) => {
    const at = callerInApp();
    const timer = begin(() => {
      if (start === "setTimeout") left.delete(timer);
      run();
    }, ms);
    if (at !== null) left.set(timer, `${start} (${at})`);
    return timer;
  });
  vi.stubGlobal(stop, (timer?: NodeJS.Timeout) => {
    left.delete(timer);
    end(timer);
  });
}

function watchFrames(): void {
  const { requestAnimationFrame: begin, cancelAnimationFrame: end } = globalThis;
  vi.stubGlobal("requestAnimationFrame", (draw: FrameRequestCallback) => {
    const at = callerInApp();
    const frame = begin((now) => {
      left.delete(`frame ${frame}`);
      draw(now);
    });
    if (at !== null) left.set(`frame ${frame}`, `requestAnimationFrame (${at})`);
    return frame;
  });
  vi.stubGlobal("cancelAnimationFrame", (frame: number) => {
    left.delete(`frame ${frame}`);
    end(frame);
  });
}

type Listening = Parameters<EventTarget["addEventListener"]>;
const captures = (options: Listening[2]) => (typeof options === "object" ? options.capture === true : options === true);
function watchListeners(target: Window | Document): void {
  const held: { key: symbol; type: string; listener: unknown; capture: boolean }[] = [];
  const [add, remove] = [target.addEventListener.bind(target), target.removeEventListener.bind(target)];
  const adding = (...[type, listener, options]: Listening) => {
    const at = callerInApp();
    if (at !== null) {
      const key = Symbol(type);
      held.push({ key, type, listener, capture: captures(options) });
      left.set(key, `${type} のリスナー (${at})`);
    }
    if (listener !== null) add(type, listener, options);
  };
  const removing = (...[type, listener, options]: Listening) => {
    const same = held.findIndex(
      (one) => one.type === type && one.listener === listener && one.capture === captures(options),
    );
    for (const { key } of same === -1 ? [] : held.splice(same, 1)) left.delete(key);
    if (listener !== null) remove(type, listener, options);
  };
  Object.assign(target, { addEventListener: adding, removeEventListener: removing });
}

/** 数えはじめる。テストのファイルごとに 1 度。 */
export function watchLeaks(): void {
  watchTimer("setTimeout", "clearTimeout");
  watchTimer("setInterval", "clearInterval");
  watchFrames();
  watchListeners(window);
  watchListeners(document);
}

/** アプリ役の `api.onX`: 購読を始め、やめる関数を返す。 */
export const subscribed = (name: string) => (): Promise<() => void> => {
  const key = Symbol(name);
  left.set(key, `${name} の購読`);
  return Promise.resolve(() => {
    left.delete(key);
  });
};

/** いま残っているもの。 */
export const leftovers = (): string[] => Array.from(left.values());

/** 数え直す: 残したテストだけを落とし、次のテストは落とさない。 */
export function forgetLeaks(): void {
  left.clear();
}
