// ワープのマーカーのドラッグと矢印: 動かしているあいだは画面だけが変わり、離したときに 1 つだけ送る。1 px が 100 フレームで、打音の頭は
// 60・300・420 px (src/test/samplerFixture.ts)。
import { act, fireEvent, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { WarpMarker } from "../types";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { changed, clipApp, commandsSent, openClip, PAD, sentAll, song, warped } from "./clipHarness";
import { audioClip } from "./clipFixtures";
import { press, reading, REFS, strip, WARPED } from "./warpHarness";

vi.mock(import("../api"));

const marked = (markers: readonly WarpMarker[]) => song({ warp: { ...warped(), markers: [...markers] } });
const moved = (frame: number, marker = 2) => ({ type: "warp_marker_move", ...REFS, marker, frame, beat: 1 });
const flags = () => document.querySelector(".marker-flags")?.getAttribute("d");
const beats = () => Array.from(document.querySelectorAll(".wave-beat, .wave-bar"), (line) => line.getAttribute("x1"));

/** 真ん中のマーカーを掴んで、`x` まで動かす。 */
async function carry(x: number, more: object = {}) {
  const user = await openClip({ project: WARPED });
  down(strip(), 240);
  move(strip(), x, 0, more);
  return user;
}
/** 真ん中のマーカーを選んで、帯にフォーカスを置く。 */
async function choose() {
  const user = await openClip({ project: WARPED });
  await press(240);
  act(() => {
    strip().focus();
  });
  return user;
}

test("a drag changes only the picture, and the release sends one move that is a step of its own", async () => {
  await carry(270);
  expect(flags()).toBe("M0.00 0v10M562.50 0v10M1000.00 0v10");
  expect(beats()).toContain("562.5");
  expect(reading()).toBeUndefined();
  expect(screen.getByText("1 拍目を 562.5 ms に · 離すと確定")).not.toBeNull();
  await settled();
  expect(commandsSent()).toEqual([]);
  up(strip(), 280);
  await settled();
  expect(sentAll()).toEqual([{ command: moved(28_000), gesture: undefined }]);
  expect(reading()).toBe("マーカー 2 / 3 · 音の 583.3 ms");
});

test("a small press on a marker, or one that comes back, sends nothing", async () => {
  await carry(242);
  up(strip(), 242);
  down(strip(), 240);
  move(strip(), 280);
  move(strip(), 240);
  up(strip(), 240);
  await settled();
  expect(commandsSent()).toEqual([]);
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
});

test("a marker is taken by a hit nearby, and ⌘ at the release lets it go", async () => {
  await carry(296);
  expect(screen.getByText(/625 ms に \(打音の頭\)/u)).not.toBeNull();
  up(strip(), 296, 0, { metaKey: true });
  await settled();
  down(strip(), 296);
  up(strip(), 303);
  await settled();
  expect(commandsSent()).toEqual([moved(29_600), moved(30_000)]);
});

test("a press near a hit adds the marker on the hit, and with ⌘ where it was pressed", async () => {
  await openClip({ project: WARPED });
  await press(64);
  down(strip(), 416, 0, { metaKey: true });
  await settled();
  const add = { type: "warp_marker_add", ...REFS, beat: null };
  expect(commandsSent()).toEqual([
    { ...add, frame: 6000 },
    { ...add, frame: 41_600 },
  ]);
  expect(document.querySelector(".marker-hits")?.getAttribute("d")).toBe("M125 6v4M625 6v4M875 6v4");
});

test("Escape and a window that goes behind end the drag without sending", async () => {
  const user = await carry(280);
  await user.keyboard("{Escape}");
  expect(flags()).toBe("M0.00 0v10M500.00 0v10M1000.00 0v10");
  up(strip(), 280);
  down(strip(), 240);
  move(strip(), 280);
  fireEvent.blur(window);
  expect(flags()).toBe("M0.00 0v10M500.00 0v10M1000.00 0v10");
  up(strip(), 280);
  await settled();
  expect(commandsSent()).toEqual([]);
});

test.each([
  ["another marker moved", marked(warped().markers.with(2, { frame: 48_000, beat: 2.5 }))],
  ["the marker went away", marked(warped().markers.toSpliced(1, 1))],
  ["the sound was replaced", song({ warp: warped() }, audioClip({ id: 51, asset: PAD.id }))],
  ["warp was turned off", song({ warp: warped(false) })],
])("a drag ends when %s elsewhere", async (_, project) => {
  await carry(280);
  const held = strip();
  changed(1, { project });
  changed(2, { project: WARPED });
  up(held, 280);
  await settled();
  expect(commandsSent()).toEqual([]);
});

test("keys and a second finger do nothing to a marker that is being dragged", async () => {
  const user = await carry(280);
  act(() => {
    strip().focus();
  });
  await user.keyboard("{Delete}{ArrowRight}{Enter}{Meta>}{ArrowRight}{/Meta}");
  expect(screen.queryByRole("textbox", { name: "選んだマーカーの新しい拍" })).toBeNull();
  fireEvent.pointerDown(strip(), { clientX: 120, button: 0, pointerId: 2 });
  await settled();
  expect(commandsSent()).toEqual([]);
  up(strip(), 280);
  await settled();
  expect(commandsSent()).toEqual([moved(28_000)]);
});

test("a refused move leaves the marker chosen where it was", async () => {
  await carry(280);
  answering(() => ({ kind: "rejected", message: "too fast" }));
  up(strip(), 280);
  await settled();
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
});

test("arrows move by 10 ms, with ⇧ by 1 ms, and quick steps are one gesture of the marker", async () => {
  const user = await choose();
  const release = hold();
  await user.keyboard("{ArrowRight}{ArrowRight}{Shift>}{ArrowLeft}{/Shift}");
  await release();
  expect(commandsSent()).toEqual([moved(24_480), moved(24_960), moved(24_912)]);
  const keys = new Set(sentAll().map(({ gesture }) => gesture));
  expect(keys.size).toBe(1);
  expect(Array.from(keys)[0]).toMatch(/^0a1:marker:51:2:/u);
  expect(reading()).toBe("マーカー 2 / 3 · 音の 519 ms");
});

test("a press on the marker while its step is on its way keeps it chosen", async () => {
  const user = await choose();
  const release = hold();
  await user.keyboard("{ArrowRight}");
  await press(240);
  await release();
  expect(reading()).toBe("マーカー 2 / 3 · 音の 510 ms");
});

test("a sound with more hits than are marked says how many are left out", async () => {
  await openClip({ project: song({ warp: warped() }, audioClip({ id: 51, asset: PAD.id })) });
  expect(screen.getByText(/うしろの 904 個は、拡大すると/u)).not.toBeNull();
});

test("after an undo of the steps the marker is still the chosen one", async () => {
  const user = await choose();
  await user.keyboard("{ArrowRight}{ArrowRight}");
  await settled();
  answering(clipApp(WARPED));
  await user.keyboard("{Meta>}z{/Meta}");
  await settled();
  expect(reading()).toBe("マーカー 2 / 3 · 音の 500 ms");
  await user.keyboard("{ArrowLeft}");
  await settled();
  expect(commandsSent().at(-1)).toEqual(moved(23_520));
});

test("steps before and after another choice are two gestures", async () => {
  const user = await choose();
  await user.keyboard("{ArrowRight}");
  await settled();
  await user.keyboard("{Meta>}{ArrowLeft}{ArrowRight}{/Meta}{ArrowRight}");
  await settled();
  expect(new Set(sentAll().map(({ gesture }) => gesture)).size).toBe(2);
});

test("Option and the arrows go to the hits, and never past a neighbour", async () => {
  const user = await choose();
  await user.keyboard("{Alt>}{ArrowRight}{ArrowRight}{ArrowRight}{ArrowLeft}{/Alt}");
  await settled();
  expect(commandsSent()).toEqual([moved(30_000), moved(42_000), moved(30_000)]);
});
