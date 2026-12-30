// フォーカスのあった部品を、CLI が消しても、フォーカスが画面のどこかの区画に残ること。どの画面の、どの種類の部品でも。
// 画面を半分ずつ、別のファイル (focus1.test.tsx から) で見る: 1 つのファイルは 1 つの作業者でしか動かない。
import { act, cleanup, fireEvent } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { external, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { project } from "./fixtures";
import { SCREENS, STATE } from "./operationScreens";
import { nameOf } from "./screenSteps";

/** 画面を、いくつのファイルに分けるか。増やしたら、focus<番号>.test.tsx を足す (足さないと focus.test.tsx が落ちる)。 */
export const HALVES = 2;

const FOCUSABLE = "button:not(:disabled), select:not(:disabled), input:not(:disabled), [tabindex]";
/** 同じ種類の部品は、1 つで代表する: 何の中の、何をする、どの部品か。 */
const kindOf = (element: HTMLElement) =>
  [
    element.closest("section, header, main, [role=alertdialog]")?.className,
    element.tagName,
    element.dataset["operation"] ?? element.className,
  ].join(" ");
/** フォーカスを受け取れるものの、種類ごとに 1 つめの番号。 */
function representatives(): number[] {
  const found = new Map<string, number>();
  for (const [index, element] of focusable().entries())
    if (!found.has(kindOf(element))) found.set(kindOf(element), index);
  return Array.from(found.values());
}
const focusable = () =>
  Array.from(document.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    (element) => element.closest("[inert]") === null,
  );

export async function show(name: string) {
  cleanup();
  serve(STATE);
  await renderApp();
  await SCREENS[name]?.();
  await settled();
}

/** 画面 `name` の `index` 番めの部品にフォーカスがあるときに、CLI が中身を空にして、Enter を押したあとの、困ったこと。 */
async function emptied(name: string, index: number): Promise<string[]> {
  await show(name);
  const element = focusable()[index];
  if (element === undefined) throw new Error(`${name}: 部品 ${index} がありません`);
  act(() => {
    element.focus();
  });
  const before = requests().length;
  act(() => {
    external({ project: project({ tracks: [], mappings: [], assets: [] }), revision: 9, samples: [] }, { op: "show" });
  });
  await settled();
  if (element.isConnected && !element.matches(":disabled")) return [];
  const now = document.activeElement;
  if (now === null || now === document.body || !now.isConnected) return [`${nameOf(element)}: フォーカスが無くなった`];
  fireEvent.keyDown(now, { key: "Enter" });
  await settled();
  const wrong = now.matches("button, [role=slider]") && now.closest("[role=alertdialog]") === null;
  return wrong || requests().length > before ? [`${nameOf(element)}: ${nameOf(now)} が、代わりに押される`] : [];
}

/** `half` 番めの組の画面を見るテストを並べる。`vi.mock(import("../api"))` は、呼ぶファイルが書く。 */
export function sweepFocus(half: number): void {
  beforeEach(() => {
    vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  });

  test.for(Object.keys(SCREENS).filter((_, index) => index % HALVES === half - 1))(
    "on %s, whatever had the focus, an outside change that takes it away leaves the focus on the screen",
    { timeout: 60_000 },
    async (name, { signal }) => {
      await show(name);
      const wrong: string[] = [];
      for (const index of representatives()) {
        signal.throwIfAborted();
        // oxlint-disable-next-line no-await-in-loop -- 1 つ確かめるたびに、同じ画面を作り直す
        wrong.push(...(await emptied(name, index)));
      }
      expect(wrong).toEqual([]);
    },
  );
}
