// 途中のもの (ドラッグ、打ちかけ、消してよいかの確認) は、付いていたものと一緒に終わる: CLI が消し、Undo で同じ ID のまま戻っても、
// 続きにならず、終わりの操作 (離す、Enter) は何も送らない。途中の状態を足したら、ここにも 1 件足す (下の検査が、足りないものを言う)。
import { act } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { answering, external, renderApp, requests, serve } from "./appHarness";
import { chainApp, settled } from "./chainHarness";
import { view } from "./fixtures";
import { OUTSIDE, unfounded } from "./outsideChanges";
import { guiSources } from "./sources";
import { CASES, SONG } from "./unfinishedCases";

vi.mock(import("../api"));

test.each(CASES)(
  "$what ends with what it belongs to, and is not taken up again",
  async ({ begin, trace, gone, from = SONG, outside }) => {
    serve(view({ project: from }));
    answering(chainApp);
    await renderApp();
    const finish = await begin();
    expect(document.querySelector(trace), "途中になっていません").not.toBeNull();
    const before = requests().length;
    act(() => {
      external({ project: gone, revision: 1 }, { op: "show" });
    });
    outside?.(false);
    await settled();
    expect(document.querySelector(trace)).toBeNull();
    act(() => {
      external({ project: from, revision: 2 }, { op: "show" });
    });
    outside?.(true);
    await settled();
    expect(document.querySelector(trace)).toBeNull();
    finish();
    await settled();
    expect(requests().slice(before)).toEqual([]);
  },
);

test.each(CASES.flatMap((one) => Object.entries(OUTSIDE).map(([outside, change]) => ({ one, outside, change }))))(
  "what $one.what relies on still holds when it is sent after $outside changed",
  async ({ one: { begin, from = SONG }, change }) => {
    serve(view({ project: from }));
    answering(chainApp);
    await renderApp();
    const finish = await begin();
    const before = requests().length;
    act(() => {
      external({ project: change(from), revision: 1 }, { op: "show" });
    });
    await settled();
    finish();
    await settled();
    expect(unfounded(requests().slice(before), from, change(from))).toEqual([]);
  },
);

test("everything that holds something unfinished is in the list above", () => {
  const holders = guiSources()
    .filter(({ text }) => /\b(?:useBound|usePointerHold|liveDrafts|askingNow)\b[<(]|\bPRESSES\.startLfo\b/u.test(text))
    .map(({ path }) => path)
    .filter((path) => !/^(?:hooks\/(?:useBound|usePointerHold)|logic\/\w+)\.ts$/u.test(path));
  expect(
    new Set(holders),
    "途中の状態を持つものを足したら、src/test/unfinishedCases.ts の CASES に 1 件足してください (付いていたものが消え、同じ ID で戻っても、続きにしないこと)。",
  ).toEqual(new Set(CASES.map(({ owner }) => owner)));
});
