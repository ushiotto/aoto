// トランスポートの帯: 押したボタンが送る Command、帯に出る状態、下の帯に出る CLI の行。
import { act, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, live, renderApp, requests, seen, sent, serve } from "./appHarness";
import type { PlayheadChange } from "../types";
import { playhead, playing, project, runtime, transport, view } from "./fixtures";

vi.mock(import("../api"));

/** 送った Command の数。 */
const count = () => requests().filter((request) => request.op === "dispatch").length;

beforeEach(() => {
  serve();
});

test("play and stop send the runtime commands and show their CLI lines", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "再生" }));
  expect(sent()).toEqual({ type: "transport_start" });
  expect(requests().at(-1)).toEqual({ op: "dispatch", command: { type: "transport_start" }, ...seen() });
  expect(await screen.findByText(live("transport-start"))).toBeDefined();

  await user.click(screen.getByRole("button", { name: "停止" }));
  expect(sent()).toEqual({ type: "transport_stop" });
  expect(await screen.findByText("$ aoto --live transport-stop")).toBeDefined();
});

test("the bar shows what the project and the runtime hold", async () => {
  serve(
    view({
      project: project({
        transport: transport({
          time_signature: { numerator: 7, denominator: 8 },
          loop: { enabled: true, start: 3.5, end: 10.5 },
          metronome: { enabled: true, level_db: -12, count_in_bars: 0 },
        }),
      }),
      runtime: playing(10, 50).runtime,
      // 時刻のない位置: 画面は、時間で進めない。
      playhead: playhead({ beats: 5.125, position: { bar: 2, beat: 4, tick: 60 }, rolling: true }),
    }),
  );
  await renderApp();
  expect(screen.getByRole("button", { name: "再生" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button", { name: "ループ" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button", { name: "メトロノーム" }).getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByLabelText("再生位置").textContent).toBe("2:4:060");
  expect(screen.getByLabelText("拍子の分子").textContent).toBe("7");
  expect(screen.getByLabelText<HTMLSelectElement>("拍子の分母").value).toBe("8");
  expect(screen.getByLabelText<HTMLInputElement>("ループの始まり").value).toBe("2:1:000");
  expect(screen.getByLabelText<HTMLInputElement>("ループの終わり").value).toBe("4:1:000");
});

test("a stopped transport shows nothing pressed and the commanded position", async () => {
  serve(view({ runtime: runtime(), playhead: playhead({ beats: 6, position: { bar: 2, beat: 3, tick: 0 } }) }));
  await renderApp();
  expect(screen.getByRole("button", { name: "再生" }).getAttribute("aria-pressed")).toBe("false");
  expect(screen.getByRole("button", { name: "ループ" }).getAttribute("aria-pressed")).toBe("false");
  expect(screen.getByLabelText("再生位置").textContent).toBe("2:3:000");
});

test("the toggles and the signature send edits made from the current project", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "ループ" }));
  expect(sent()).toEqual({ type: "loop_set_enabled", enabled: true });
  expect(await screen.findByText(live("loop-set-enabled true"))).toBeDefined();

  answering({ revision: 1 });
  await user.click(screen.getByRole("button", { name: "メトロノーム" }));
  expect(sent()).toEqual({ type: "metronome_set_enabled", enabled: true });

  await user.click(screen.getByRole("button", { name: "拍子の分子を上げる" }));
  expect(sent()).toEqual({ type: "time_signature_set", numerator: 5, denominator: 4 });
  await user.click(screen.getByRole("button", { name: "拍子の分子を下げる" }));
  expect(sent()).toEqual({ type: "time_signature_set", numerator: 3, denominator: 4 });
  await user.selectOptions(screen.getByLabelText("拍子の分母"), "8");
  expect(sent()).toEqual({ type: "time_signature_set", numerator: 4, denominator: 8 });
});

test("the loop range is sent when a field is left, as it was typed", async () => {
  const user = await renderApp();
  const start = screen.getByLabelText<HTMLInputElement>("ループの始まり");
  const end = screen.getByLabelText<HTMLInputElement>("ループの終わり");
  expect([start.value, end.value]).toEqual(["1:1:000", "2:1:000"]);

  // 変えずに出ても、何も送らない。
  await user.click(start);
  await user.tab();
  expect(count()).toBe(0);

  await user.clear(end);
  await user.type(end, "5:1{Enter}");
  expect(sent()).toEqual({
    type: "loop_set",
    start: 0,
    end: { bar: 5, beat: 1, tick: 0 },
  });
  expect(await screen.findByText(live("loop-set 0 5:1:0"))).toBeDefined();

  // 読めない書き方は、送らずに、もとの表示に戻す。
  const before = count();
  await user.clear(start);
  await user.type(start, "soon{Enter}");
  expect(count()).toBe(before);
  expect(screen.getByLabelText<HTMLInputElement>("ループの始まり").value).toBe("1:1:000");
});

test("editing one end of the loop leaves the other exactly as it was", async () => {
  // 0.101 拍は 1:1:048 と表示される (0.1 拍)。触っていない側は、表示した文字ではなく、もとの数を送る。
  const loop = { enabled: true, start: 0.101, end: 2.0003 };
  serve(view({ project: project({ transport: transport({ loop }) }) }));
  const user = await renderApp();
  const end = screen.getByLabelText<HTMLInputElement>("ループの終わり");
  await user.clear(end);
  await user.type(end, "5:1{Enter}");
  expect(sent()).toEqual({ type: "loop_set", start: 0.101, end: { bar: 5, beat: 1, tick: 0 } });
  const start = screen.getByLabelText<HTMLInputElement>("ループの始まり");
  await user.clear(start);
  await user.type(start, "1:2{Enter}");
  expect(sent()).toMatchObject({ type: "loop_set", start: { bar: 1, beat: 2, tick: 0 } });
});

test("a stop is still at once, even when the answer was read before the audio thread saw it", async () => {
  const frames = vi.spyOn(window, "requestAnimationFrame");
  serve(
    view({
      runtime: runtime(),
      playhead: playhead({ beats: 6, position: { bar: 2, beat: 3, tick: 0 }, rolling: true, at_ms: 5 }),
    }),
  );
  await renderApp();
  expect(screen.getByLabelText("再生位置").textContent).toBe("2:3:000");
  expect(frames).not.toHaveBeenCalled();
  frames.mockRestore();
});

/** アプリが、位置の訂正を知らせてきた。 */
const move = (change: PlayheadChange) => {
  act(() => {
    vi.mocked(api.onPlayheadMoved).mock.lastCall?.[0](change);
  });
};

test("after play the position waits for the correction, then moves; a correction that beats its answer is kept", async () => {
  const frames = vi.spyOn(window, "requestAnimationFrame");
  const user = await renderApp();
  const started = { ...runtime(), transport: { ...runtime().transport, playing: true, starts: 1 } };
  // 答えの位置は、音声スレッドに当たる前のもの: 動かさない。
  answering({ runtime: started, playhead: playhead({ at_ms: 10, pending: true }) });
  await user.click(screen.getByRole("button", { name: "再生" }));
  await screen.findByText(live("transport-start"));
  expect(frames).not.toHaveBeenCalled();
  const { document } = view();
  move({ document, sequence: "1", playhead: playhead({ beats: 1, rolling: true, at_ms: 20 }) });
  expect(frames).toHaveBeenCalled();

  // 次の答え (通し番号 2) より先に、その訂正が届く。
  frames.mockClear();
  move({ document, sequence: "2", playhead: playhead({ beats: 6, at_ms: 40 }) });
  answering({ runtime: runtime(), playhead: playhead({ beats: 2, rolling: true, at_ms: 30, pending: true }) });
  await user.click(screen.getByRole("button", { name: "停止" }));
  await screen.findByText("$ aoto --live transport-stop");
  expect(screen.getByLabelText("再生位置").textContent).toBe("2:3:000");
  frames.mockRestore();
});

test("the launch settings of the song are chosen in the transport bar", async () => {
  const user = await renderApp();
  await user.selectOptions(screen.getByRole("combobox", { name: "起動が待つ境界" }), "4 小節");
  expect(sent()).toEqual({ type: "launch_set_quantize", quantize: "four_bars" });
  expect(await screen.findByText(live("launch-set-quantize four_bars"))).toBeDefined();
  await user.selectOptions(screen.getByRole("combobox", { name: "シーンの空きスロット" }), "続ける");
  expect(sent()).toEqual({ type: "launch_set_empty_slots", empty_slots: "leave" });
});
