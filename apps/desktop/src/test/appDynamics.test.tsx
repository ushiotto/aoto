// コンプレッサーの画面: 鍵を選ぶ、選べない鍵の理由、下げている量。
import { within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { Meter } from "../types";
import { answering, renderApp, sent, serve, tellMeters } from "./appHarness";
import { chainApp, panel } from "./chainHarness";
import { compressorDevice } from "./deviceFixtures";
import { project, track, view } from "./fixtures";

vi.mock(import("../api"));

const KEY = "Bass 6 Compressor の鍵";
const silent: Meter = { peak_db: [null, null], rms_db: [null, null], samples_over_0db: 0, samples_not_finite: 0 };

async function openCompressor(key: number | null) {
  const devices = [...track().devices, compressorDevice({ key })];
  const tracks = [track({ devices }), track({ id: 11, name: "Kick" }), track({ id: 12, name: "Pad" })];
  const refused_keys = [
    {
      device: 1008,
      sources: [{ reason: "a loop", why: { name: "routing", of: { name: "loop", of: 10 } } as const, to: [10, 12] }],
    },
  ];
  serve(view({ project: project({ tracks }), refused_keys }));
  answering(chainApp);
  const user = await renderApp();
  await user.click(within(document.body).getByRole("button", { name: "Bass のデバイスチェーン" }));
  await user.click(panel().getByRole("button", { name: "Bass 6 Compressor" }));
  return user;
}

test("the key is chosen by ID, back to the own input too, and a refused one says why and cannot be chosen", async () => {
  const user = await openCompressor(null);
  const select = panel().getByRole<HTMLSelectElement>("combobox", { name: KEY });
  expect(select.value).toBe("");
  const options = within(select).getAllByRole<HTMLOptionElement>("option");
  expect(options.map(({ text, disabled }) => [text, disabled])).toEqual([
    ["自分の入力", false],
    ["02 Kick", false],
    [expect.stringMatching(/^03 Pad — 「Bass」の音が、自分に戻ってきます/u), true],
  ]);
  const command = { type: "device_set_key", track: { id: 10 }, device: { id: 1008 } };
  await user.selectOptions(select, "11");
  expect(sent()).toEqual({ ...command, source: { id: 11 } });
});

test("a keyed compressor shows its key and can go back to its own input", async () => {
  const user = await openCompressor(11);
  const select = panel().getByRole<HTMLSelectElement>("combobox", { name: KEY });
  expect(select.value).toBe("11");
  await user.selectOptions(select, "");
  expect(sent()).toMatchObject({ type: "device_set_key", source: null });
});

test("the reduction moves with the meters, and goes back when nothing is reported", async () => {
  await openCompressor(null);
  const reduction = panel().getByRole("figure", { name: "Bass 6 Compressor が下げている量" });
  expect(reduction.textContent).toBe("0.0 dB");
  await tellMeters({
    tracks: [],
    master: silent,
    reductions: [{ device: 1008, reduction_db: 12.04, key_wait_frames: 38 }],
  });
  expect(reduction.textContent).toBe("-12.0 dB");
  expect(panel().getByText("遅れ 110 フレーム (2.29 ms、うち鍵待ち 38)")).toBeTruthy();
  expect(reduction.querySelector<HTMLElement>(".reduction-bar")?.style.width).toBe("50%");
  await tellMeters({ tracks: [], master: silent, reductions: [] });
  expect(reduction.textContent).toBe("0.0 dB");
});
