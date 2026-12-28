// 値の書き換えは、押した・打ちはじめた・掴んだときに見ていた音にだけ当たる (src/logic/held.ts)。
import { expect, test, vi } from "vitest";
import { gripLeft } from "../logic/waveform";
import { answering } from "./appHarness";
import { down, hold, move, settled } from "./chainHarness";
import { BREAK } from "./clipFixtures";
import { changed, clipApp, commandsSent, face, grip, openClip, song } from "./clipHarness";
import { screen } from "@testing-library/react";

vi.mock(import("../api"));

const AT = { track: { id: 90 }, scene: { clip: 51 } };
const undo = () => screen.getByRole("button", { name: "Undo" });
const LOOPING = { looping: true, loop_span: { start: 12_000, end: 36_000 } };
const HANDLES = ["区間の始点", "区間の終点", "ループの始点", "ループの終点", "鳴り始め"] as const;

test.each(HANDLES)(
  "an arrow on '%s' pressed before an undo lands does not move the sound it brings back",
  async (name) => {
    const user = await openClip({ project: song(LOOPING) });
    const other = { asset: 72, region: { start: 4800, end: 43_200 }, start: 4800 };
    answering(clipApp(song({ ...LOOPING, ...other, loop_span: { start: 9600, end: 38_400 } })));
    const deliver = hold();
    await user.click(undo());
    grip(name).focus();
    await user.keyboard("{ArrowRight}{Delete}");
    await deliver();
    expect(commandsSent()).toEqual([{ type: "undo" }]);
  },
);

/** いまのファイルより長い範囲。端を動かすと、反対の端も中に収まる (両端が変わる)。 */
const LONG = { looping: true, region: { start: 12_000, end: 96_000 }, loop_span: { start: 12_000, end: 96_000 } };

test.each(["区間の始点", "ループの始点"])(
  "an arrow on '%s' that would mend a shorter file is not sent to the longer one the undo brings back",
  async (name) => {
    const longer = { ...BREAK.source, frames: 96_000, content: { bytes: 192_000, sha256: "longer" } };
    const user = await openClip({ project: song(LONG) });
    answering(clipApp({ ...song(LONG), assets: [{ ...BREAK, source: longer }] }));
    const deliver = hold();
    await user.click(undo());
    grip(name).focus();
    await user.keyboard("{ArrowRight}");
    await deliver();
    expect(commandsSent()).toEqual([{ type: "undo" }]);
  },
);

test("an arrow pressed before an undo of the same sound lands moves only its own end", async () => {
  const user = await openClip();
  answering(clipApp(song({ region: { start: 9600, end: 24_000 } })));
  const deliver = hold();
  await user.click(undo());
  grip("区間の始点").focus();
  await user.keyboard("{ArrowRight}");
  await deliver();
  expect(commandsSent()[1]).toMatchObject({ type: "clip_set_region", ...AT, end: 24_000 });
});

test.each([
  ["another file", { asset: 72 }, 0, []],
  ["the same sound at another pitch", { transpose: 3 }, 1, [-6]],
] as const)("a half-typed gain, then %s", async (_what, change, drafts, values) => {
  const user = await openClip();
  face().getByRole("slider", { name: "Loops Break Gain" }).focus();
  await user.keyboard("{Enter}-6");
  changed(3, { project: song(change) });
  expect(face().queryAllByRole("textbox", { name: /の新しい値$/u })).toHaveLength(drafts);
  await user.keyboard("{Enter}");
  await settled();
  expect(commandsSent()).toMatchObject(values.map((value) => ({ param: "gain_db", value })));
});

test("escape after a drag on a sound that got shorter leaves the region as it was", async () => {
  const user = await openClip({ project: song({ region: { start: 0, end: 60_000 } }) });
  const start = grip("区間の始点");
  down(start, 0);
  move(start, 60);
  await settled();
  expect(start.style.left).toBe(gripLeft(0.2));
  await user.keyboard("{Escape}");
  await settled();
  expect(commandsSent()).toEqual([]);
  expect(start.style.left).toBe(gripLeft(0));
});
