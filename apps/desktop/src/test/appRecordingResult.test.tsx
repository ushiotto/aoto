// 録音の結果: 何が起きたかと、することを言い、片づけるまで出しておく。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { TakeResult } from "../types";
import { external, renderApp, requests, serve } from "./appHarness";
import { settled } from "./chainHarness";
import { view } from "./fixtures";
import { present } from "./present";
import { recordingBecomes, tellRecording } from "./recordingHarness";
import { kept, recording, studio, summary, takeResult } from "./recordingScene";

vi.mock(import("../api"));

const bar = () => screen.queryByRole("region", { name: "録音" });
const result = () => screen.queryByRole("region", { name: "録音の結果" });
const press = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }), { detail: 1 });
  await settled();
};

beforeEach(() => {
  serve(view({ project: studio() }));
});

const RESULTS: [string, Partial<TakeResult>, string[]][] = [
  ["placed", {}, ["録音しました (2.0 秒)"]],
  ["kept", { fate: kept("other_document") }, ["テイクとして残しました", "別の文書を開きました"]],
  [
    "refused by macOS",
    {
      fate: { state: "nothing" },
      frames: 0,
      summary: null,
      refusal: { reason: "permission_denied", message: "denied" },
    },
    ["録音しませんでした", "プライバシーとセキュリティ"],
  ],
  ["with gaps and xruns", { gaps: [{ at: 0, frames: 480, why: "device" }], xruns: 2 }, ["欠け 1 か所", "知らせ 2 回"]],
  ["silent", { summary: summary({ silent: true }) }, ["すべて無音"]],
];
test("what went wrong is one message that is read out once, in the place that told of the recording", async () => {
  await renderApp();
  recordingBecomes({ recording: recording() });
  const said = within(present(bar())).getByRole("status");
  recordingBecomes({ take: takeResult({ fate: kept("other_document") }) });
  const now = within(present(result())).getByRole("status");
  expect(now).toBe(said);
  expect(now.textContent).toContain("テイクとして残しました");
  expect(now.textContent).toContain("別の文書を開きました");
});

test.each(RESULTS)(
  "a result that is %s says so until it is put away, and does not come back",
  async (_, change, words) => {
    await renderApp();
    recordingBecomes({ recording: recording() });
    const ended = recordingBecomes({ take: takeResult(change) });
    expect(bar()).toBeNull();
    for (const word of words) expect(result()?.textContent).toContain(word);
    await press("録音の結果を片づける");
    expect(result()).toBeNull();
    tellRecording(ended);
    act(() => {
      external({}, { op: "show" });
    });
    expect(result()).toBeNull();
    expect(requests()).toEqual([]);
    // 次の録音の結果は、また出る。
    recordingBecomes({ take: takeResult({ take: "00000000000000d1.1" }) });
    expect(result()).not.toBeNull();
  },
);

test("a result put away does not come back after another one was put away too", async () => {
  await renderApp();
  recordingBecomes({ take: takeResult() });
  await press("録音の結果を片づける");
  recordingBecomes({ take: takeResult({ take: "00000000000000d1.1" }) });
  await press("録音の結果を片づける");
  recordingBecomes({ take: takeResult() });
  expect(result()).toBeNull();
});
