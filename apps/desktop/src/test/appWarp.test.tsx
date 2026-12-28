// オーディオクリップのワープの段: 入り切りと、もとのテンポ。1 回の操作は依頼 1 つ。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { down, move, settled, up } from "./chainHarness";
import { audioBecomes } from "./appHarness";
import { audioClip } from "./clipFixtures";
import { changed, commandsSent, COPY, face, grip, openClip, sentAll, song, states, warped } from "./clipHarness";
import { audioReport, audioStatus, stream } from "./fixtures";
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

test("a fade dragged over a marker ends under the pointer, wherever it was gripped", async () => {
  // 前の半分は 1 拍 (0.5 秒)、後ろの半分は 2 拍 (1 秒)。枠は 300 px。
  const markers = [0, 1, 3].map((beat, at) => ({ frame: at * 24_000, beat }));
  await openClip({ project: song({ warp: { ...warped(), markers }, fade_in_ms: 400 }) });
  // 40% にあるハンドルを、少しずれたところで掴み、60% へ。
  down(grip("フェードイン"), 123);
  move(grip("フェードイン"), 183);
  up(grip("フェードイン"), 183);
  await settled();
  expect(commandsSent().at(-1)).toEqual({ type: "clip_set_sound", ...REFS, param: "fade_in_ms", value: 700 });
});

test("the overlap of a stretched loop is the one at the rate of the open output, and follows it", async () => {
  // 打音 (42,000) のすぐあとから、ゆっくり鳴らしてくり返す。
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 48_000, beat: 4 },
  ];
  const loop = { looping: true, loop_span: { start: 42_260, end: 48_000 }, loop_fade_ms: 100 };
  await openClip({ project: song({ ...loop, warp: { enabled: true, mode: "beats", markers } }) });
  expect(face().getByText(/実際は/u)).toBeDefined();
  act(() => {
    audioBecomes(audioReport(audioStatus({ serial: 5, stream: stream(96_000) })));
  });
  await settled();
  expect(face().queryByText(/実際は/u)).toBeNull();
  expect(face().getByText(/音量を短く下げてつなぎます/u)).toBeDefined();
});
