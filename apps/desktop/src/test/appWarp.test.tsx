// オーディオクリップのワープの段: 入り切りと、もとのテンポ。1 回の操作は依頼 1 つ。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { settled } from "./chainHarness";
import { audioClip } from "./clipFixtures";
import { changed, commandsSent, COPY, face, openClip, sentAll, song, states, warped } from "./clipHarness";
import { BARS, box, button, REFS, strip, TEMPO, WARPED } from "./warpHarness";

vi.mock(import("../api"));

test("a clip that has no tempo asks only for its bars, and turns warp on with them", async () => {
  const user = await openClip();
  expect(button("ワープ").disabled).toBe(true);
  expect(button("ワープ").title).toContain("何小節か");
  expect(box(BARS).value).toBe("");
  expect(face().queryByRole("textbox", { name: TEMPO })).toBeNull();
  expect(face().queryByRole("listbox")).toBeNull();
  expect(face().queryByRole("button", { name: "＋ マーカー" })).toBeNull();
  expect(document.querySelectorAll(".wave-beat, .wave-bar")).toHaveLength(0);
  await user.type(box(BARS), "0.5{Enter}");
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_warp_bars", ...REFS, bars: 0.5 }]);
  expect(screen.getByText(/clip-set-warp-bars id:90 clip:51 0\.5/u)).toBeDefined();
  expect(button("ワープ").getAttribute("aria-pressed")).toBe("true");
  expect(box(TEMPO).value).toBe("120");
  expect(strip()).toBeDefined();
  expect(document.querySelectorAll(".wave-beat, .wave-bar")).toHaveLength(3);
});

test("the tempo is typed, doubled and halved, and warp is turned off and on", async () => {
  const user = await openClip({ project: WARPED });
  await user.clear(box(TEMPO));
  await user.type(box(TEMPO), "174{Enter}");
  await user.click(button("もとのテンポを 2 倍にする"));
  await user.click(button("もとのテンポを半分にする"));
  await user.click(button("ワープ"));
  await settled();
  expect(face().queryByRole("listbox")).toBeNull();
  expect(box(TEMPO).value).toBe("120");
  await user.click(button("ワープ"));
  await settled();
  expect(commandsSent()).toEqual([
    { type: "clip_set_warp_tempo", ...REFS, bpm: 174 },
    { type: "clip_scale_warp", ...REFS, by: "double" },
    { type: "clip_scale_warp", ...REFS, by: "halve" },
    { type: "clip_set_warp", ...REFS, enabled: false },
    { type: "clip_set_warp", ...REFS, enabled: true },
  ]);
  expect(sentAll().map(({ gesture }) => gesture)).toEqual([undefined, undefined, undefined, undefined, undefined]);
});

test("what cannot be read is put back, and nothing is sent", async () => {
  const user = await openClip({ project: WARPED });
  await user.clear(box(TEMPO));
  await user.type(box(TEMPO), "fast{Enter}");
  await user.clear(box(BARS));
  await user.type(box(BARS), "0{Enter}");
  await settled();
  expect([box(TEMPO).value, box(BARS).value]).toEqual(["120", "0.5"]);
  expect(commandsSent()).toEqual([]);
});

test("numbers typed for one sound are not carried to another in its place", async () => {
  const user = await openClip({ project: WARPED });
  await user.clear(box(BARS));
  await user.type(box(BARS), "7");
  const other = { ...audioClip({ id: 51, asset: COPY.id }) };
  changed(1, { project: song({ warp: warped(), asset: COPY.id }, other), samples: states() });
  expect(box(BARS).value).toBe("0.5");
  await user.tab();
  await settled();
  expect(commandsSent()).toEqual([]);
});
