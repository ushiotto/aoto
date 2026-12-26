import { expect, test } from "vitest";
import { audioStatus, monitoring, project, track } from "../test/fixtures";
import type { AudioRefusalReason, Monitor, Monitoring, MonitorState } from "../types";
import { listenRequest, monitorText, qualityText } from "./monitor";

const strip = track().strip;
const song = (monitor: Monitor) =>
  project({ tracks: [track({ id: 12, name: "Voice", role: "audio", devices: [], strip: { ...strip, monitor } })] });
/** その状態の帯。`numbers` は、0 でないものだけ。 */
const said = (state: MonitorState, monitor: Monitor = "in", numbers: Partial<Omit<Monitoring, "state">> = {}) =>
  monitorText(song(monitor), audioStatus({ monitoring: monitoring(state, numbers) }));
const failed = (reason: AudioRefusalReason) => said({ state: "failed", refusal: { reason, message: "the raw words" } });

test("the ask to begin names the document and the turn that were seen; the ask to stop needs only the document", () => {
  const seen = { document: "00000000000000a1.0" };
  const start = { op: "monitor_listen", listening: true, turn: 4, expected_document: seen.document };
  expect(listenRequest(seen, { turn: 4 }, true)).toEqual(start);
  const stop = { op: "monitor_listen", listening: false, expected_document: seen.document };
  expect(listenRequest(seen, { turn: 4 }, false)).toEqual(stop);
});

test("every state that can open the input warns about howling", () => {
  const refusal = { reason: "permission_denied", message: "the raw words" } as const;
  const states: MonitorState[] = [
    { state: "off" },
    { state: "failed", refusal },
    { state: "opening" },
    { state: "idle" },
  ];
  for (const state of states) expect(said(state)?.detail).toContain("ヘッドホン");
});

test("many long names do not push the warning away", () => {
  const strips = { ...strip, monitor: "in" } as const;
  const named = (id: number) =>
    track({ id, name: "とても長い名前のトラック".repeat(5), role: "audio", devices: [], strip: strips });
  const text = monitorText(project({ tracks: [1, 2, 3, 4].map((id) => named(id)) }), audioStatus());
  expect(text?.detail).toContain("ほか 2 本");
  expect(text?.detail.length).toBeLessThan(110);
});

test("nothing is said while no track wants to hear the input", () => {
  expect(monitorText(song("off"), audioStatus())).toBeNull();
  expect(monitorText(song("in"), null)).toBeNull();
});

test("a song that wants to hear the input says that it does not yet, and warns about howling", () => {
  expect(said({ state: "off" })).toMatchObject({ title: "入力は聞いていません", listen: true, look: "idle" });
  expect(said({ state: "off" }, "auto")?.detail).toContain("Voice");
  expect(said({ state: "off" })?.detail).toContain("ヘッドホン");
});

test("while it is heard, the delay and what was lost are told, and the button stops it", () => {
  const text = said({ state: "on" });
  expect(text).toMatchObject({ title: "入力を聞いています", listen: false, look: "live" });
  expect(text?.detail).toContain("ヘッドホン");
  const numbers = { latency_ms: 24, underruns: 2, overruns: 1 };
  expect(qualityText(monitoring({ state: "on" }, numbers))).toBe("遅れ 24 ms · 途切れ 2 回 · 読み飛ばし 1 回");
  expect(qualityText(monitoring({ state: "on" }))).toBe("");
  // 聞いていないあいだ、前の数を出さない。
  expect(qualityText(monitoring({ state: "idle" }, numbers))).toBe("");
});

test("what it waits for has its own words", () => {
  expect(said({ state: "opening" })).toMatchObject({ listen: false, look: "idle" });
  expect(said({ state: "opening" })?.detail).toContain("許可");
  expect(said({ state: "idle" }, "auto")?.detail).toContain("録音の対象");
  // 聞くトラックが無くなっても、頼んだままなら、やめるボタンが残る。
  expect(said({ state: "idle" }, "off")).toMatchObject({ listen: false });
  expect(said({ state: "idle" }, "off")?.detail).toContain("Mon");
});

test("every reason that an input can be lost for says what to do; an unknown one keeps the words of the app", () => {
  const reasons: AudioRefusalReason[] = [
    "permission_denied",
    "no_device",
    "unknown_device",
    "unsupported_input",
    "input_lost",
    "open_failed",
  ];
  const details = reasons.map((reason) => String(failed(reason)?.detail));
  expect(new Set(details).size).toBe(reasons.length);
  expect(details.filter((detail) => detail.includes("the raw words"))).toEqual([]);
  expect(failed("devices_unavailable")?.detail).toContain("the raw words");
  expect(failed("input_lost")).toMatchObject({ listen: true, look: "troubled" });
});

test("a failure is not told any more once no track wants to hear the input", () => {
  const refusal = { reason: "input_lost", message: "the raw words" } as const;
  expect(said({ state: "failed", refusal }, "off")).toBeNull();
});
