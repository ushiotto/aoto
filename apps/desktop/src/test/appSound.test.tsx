// トラックの帯 (音作り) の操作。Tauri との境界 (src/api.ts) だけを差し替え、ボタンを押して送られる Command を確かめる。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, live, own, renderApp, requests, seen, sent, serve } from "./appHarness";
import { project, track } from "./fixtures";

vi.mock(import("../api"));

/** "Bass" の指し方 (fixtures のトラックの ID)。 */
const BASS = { id: 10 };

beforeEach(() => {
  serve();
});

test("gain steps by 3 dB and the new value is shown hot above 0 dB", async () => {
  const user = await renderApp();
  const louder = project({ tracks: [track({ gain_db: 3 })] });
  // 編集が通るたびに revision が 1 進む。
  answering((_request, current) => ({ project: louder, revision: current.revision + 1 }));

  await user.click(screen.getByRole("button", { name: "Bass のGainを上げる" }));
  // つまみの操作には、ジェスチャーの合言葉が付く (対象と、始めたときの revision)。
  const gain = { type: "device_set_param", track: BASS, device: { id: 1005 }, param: "gain_db" } as const;
  expect(requests()).toEqual([
    { op: "dispatch", command: { ...gain, value: 3 }, ...seen(0), gesture: own("param:1005:gain_db:0") },
  ]);
  expect(
    await screen.findByText(live("device-set-param id:10 id:1005 gain_db 3", 0, own("param:1005:gain_db:0"))),
  ).toBeDefined();
  const shown = screen.getByRole("button", { name: "Bass のGainを上げる" }).previousElementSibling;
  expect(shown?.textContent).toBe("3");
  expect(shown?.className).toBe("hot");

  await user.click(screen.getByRole("button", { name: "Bass のGainを下げる" }));
  // 続けて動かすと、同じ合言葉のまま (アプリは、Undo の 1 段にまとめる)。前提の revision は、前の応答のものに進む。
  expect(requests().at(-1)).toEqual({
    op: "dispatch",
    command: { ...gain, value: 0 },
    ...seen(1),
    gesture: own("param:1005:gain_db:0"),
  });

  // ほかの操作をはさむと、ジェスチャーは終わる。次に動かすときは、そのときの revision の合言葉になる。
  answering({ project: louder, revision: 5 });
  await user.click(screen.getByRole("button", { name: "Undo" }));
  expect(requests().at(-1)).toEqual({ op: "dispatch", command: { type: "undo" }, ...seen(2) });
  await screen.findByText(live("undo", 2));
  await user.click(screen.getByRole("button", { name: "Bass のGainを上げる" }));
  expect(requests().at(-1)).toMatchObject({ command: { ...gain, value: 6 }, gesture: own("param:1005:gain_db:5") });
});

test("every control of the track strip sends its own command", async () => {
  const user = await renderApp();

  await user.selectOptions(screen.getByLabelText("Drums の音源"), "hat");
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 11 },
    device: { id: 1101 },
    param: "instrument",
    value: "hat",
  });
  await user.selectOptions(screen.getByLabelText("Bass の歪みの種類"), "clip");
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1002 },
    param: "distortion",
    value: "clip",
  });
  await user.click(screen.getByRole("button", { name: "Bass のDriveを上げる" }));
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1002 },
    param: "drive_db",
    value: 6,
  });
  await user.click(screen.getByRole("button", { name: "Bass のビット数を下げる" }));
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1003 },
    param: "crush_bits",
    value: 16,
  });
  await user.click(screen.getByRole("button", { name: "Bass のクラッシャーのレートを下げる" }));
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1003 },
    param: "crush_rate_hz",
    value: 22050,
  });
  await user.selectOptions(screen.getByLabelText("Bass のフィルター"), "lowpass");
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1004 },
    param: "filter",
    value: "lowpass",
  });
  await user.click(screen.getByRole("button", { name: "Bass のカットオフを上げる" }));
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1004 },
    param: "cutoff_hz",
    value: 1260,
  });
  await user.click(screen.getByRole("button", { name: "Bass のレゾナンスを下げる" }));
  expect(sent()).toEqual({
    type: "device_set_param",
    track: { id: 10 },
    device: { id: 1004 },
    param: "resonance",
    value: 0.4,
  });
});
