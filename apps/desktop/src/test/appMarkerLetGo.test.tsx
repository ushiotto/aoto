// ワープのマーカーのドラッグの、離したあと: 答えが来るまで、離したところに描き、描いたとおりに押せる。通らなかったら、もとの場所に戻る。
import { expect, test, vi } from "vitest";
import { answering } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { changed, commandsSent, openClip, song, warped } from "./clipHarness";
import { press, reading, strip, WARPED } from "./warpHarness";

vi.mock(import("../api"));

const flags = () => document.querySelector(".marker-flags")?.getAttribute("d");
const beats = () => Array.from(document.querySelectorAll(".wave-beat, .wave-bar"), (line) => line.getAttribute("x1"));
const markers = () => [flags(), beats(), reading()];

/** 真ん中のマーカーを `x` へ動かして離す。 */
const carry = (from: number, x: number) => {
  down(strip(), from);
  move(strip(), x);
  up(strip(), x);
};

test("a marker stays where it was let go, with the lines and the reading, until the answer", async () => {
  await openClip({ project: WARPED });
  const release = hold();
  carry(240, 280);
  const between = markers();
  expect(between[0]).toBe("M0.00 0v10M583.33 0v10M1000.00 0v10");
  await release();
  expect(markers()).toEqual(between);
});

test("what is drawn is what a press meets, also while the answer is on its way", async () => {
  await openClip({ project: WARPED });
  const release = hold();
  carry(240, 280);
  // 描いてある場所から、続けて動かす。もとの場所には、もう無い: 押せば、足す。
  carry(280, 320);
  expect(reading()).toBe("マーカー 2 / 3 · 音の 666.7 ms");
  await release();
  await press(240);
  expect(commandsSent()).toMatchObject([
    { type: "warp_marker_move", marker: 2, frame: 28_000 },
    { type: "warp_marker_move", marker: 2, frame: 32_000 },
    { type: "warp_marker_add", frame: 24_000 },
  ]);
});

test("another marker chosen, and the first taken again, before the answer: each is the one that was pressed", async () => {
  await openClip({ project: WARPED });
  const release = hold();
  carry(240, 280);
  down(strip(), 480);
  up(strip(), 480);
  down(strip(), 280);
  up(strip(), 280);
  expect(reading()).toBe("マーカー 2 / 3 · 音の 583.3 ms");
  await release();
  expect(reading()).toBe("マーカー 2 / 3 · 音の 583.3 ms");
  expect(commandsSent()).toHaveLength(1);
});

test("a refused move goes back, and one that somebody else has overtaken gives way", async () => {
  await openClip({ project: WARPED });
  const before = flags();
  answering(() => ({ kind: "rejected", message: "too fast" }));
  const refuse = hold();
  carry(240, 280);
  await refuse();
  expect(flags()).toBe(before);
  const release = hold();
  carry(240, 280);
  changed(1, { project: song({ warp: { ...warped(), markers: warped().markers.toSpliced(1, 1) } }) });
  expect(flags()).toBe("M0.00 0v10M1000.00 0v10");
  await release();
  expect(flags()).toBe("M0.00 0v10M1000.00 0v10");
});

test("a marker brought back to where it was taken is exactly where it was", async () => {
  await openClip({ project: WARPED });
  down(strip(), 240);
  move(strip(), 296, 0, { metaKey: true });
  up(strip(), 296, 0, { metaKey: true });
  await settled();
  expect(commandsSent()).toMatchObject([{ frame: 29_600 }]);
  // 296 px のすぐ横に、打音の頭 (300 px) がある。
  for (const [back, metaKey] of [
    [296, false],
    [298, false],
    [294, true],
  ] as const) {
    down(strip(), 296);
    move(strip(), 340);
    move(strip(), back, 0, { metaKey });
    up(strip(), back, 0, { metaKey });
  }
  await settled();
  expect(commandsSent()).toHaveLength(1);
});
