// 音声の設定の欄が、いつ音声を読むか (状態と、デバイスの一覧)。Tauri との境界 (src/api.ts) だけを差し替え、送られる依頼と、出る行を確かめる。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { audioReads, listingFails, renderApp, serve, tellAudio } from "./appHarness";
import { audioStatus } from "./fixtures";

vi.mock(import("../api"));

beforeEach(() => {
  serve();
});

const indicator = () => screen.getByRole("button", { name: "音声の設定" });

async function openPreferences() {
  const user = await renderApp();
  await screen.findByText("audio 48k");
  await user.click(indicator());
  return { user, panel: within(screen.getByRole("region", { name: "音声の設定" })) };
}

// レビュー (#90): 最初の一覧を読めないと、黙ったまま、状態が「読み込み中」のままだった。
test("a device list that cannot be read is said so, and the status still shows", async () => {
  listingFails({ kind: "audio", message: "cannot list the output devices: busy" });
  const { user, panel } = await openPreferences();
  expect(await panel.findByText("デバイスの一覧を読めません: cannot list the output devices: busy")).toBeDefined();
  // 状態は、別に読んである。
  expect(panel.getByRole("status").textContent).toContain("動作中 · Speakers · 48000 Hz");
  expect(indicator().textContent).toBe("audio 48k");
  // 開き直して読めたら、消える。
  listingFails(null);
  await user.click(panel.getByRole("button", { name: "音声の設定を閉じる" }));
  await user.click(indicator());
  const again = within(screen.getByRole("region", { name: "音声の設定" }));
  expect(await again.findByRole("option", { name: "Interface" })).toBeDefined();
  expect(again.queryByText(/デバイスの一覧を読めません/u)).toBeNull();
});

// レビュー (#90): 欄を開いているあいだ、xrun の知らせのたびに、デバイスを調べ直していた。
test("notifications that carry no new event do not read the device list again", async () => {
  const { panel } = await openPreferences();
  expect(audioReads()).toBe(1);
  // 間に合わなかった回数だけが進んだ知らせ。
  tellAudio(audioStatus({ serial: 2, xruns: 1 }));
  tellAudio(audioStatus({ serial: 3, xruns: 2 }));
  await vi.waitFor(() => {
    expect(panel.getByRole("status").textContent).toContain("xruns 2");
  });
  expect(audioReads()).toBe(1);
  // 新しい出来事 (既定の出力が替わった) では、1 度だけ読み直す。同じ出来事を運ぶ知らせが続いても、もう読まない。
  const moved = audioStatus({ serial: 4, events: [{ serial: 4, kind: "default_changed" }] });
  tellAudio(moved);
  tellAudio({ ...moved, serial: 5, xruns: 3 });
  await vi.waitFor(() => {
    expect(panel.getByRole("status").textContent).toContain("xruns 3");
  });
  expect(audioReads()).toBe(2);
});

// レビュー (#90): 設定ファイルを読めなかった・書けなかったことが、次の出来事 (開いた、設定を変えた) で画面から消えていた。
test("a warning about the preferences file stays on the panel after later events, until the app drops it", async () => {
  const { panel } = await openPreferences();
  const reset = "設定ファイルを読めないので、既定の設定で始めました";
  const started = [{ serial: 1, kind: "started" } as const];
  tellAudio(audioStatus({ serial: 2, warnings: ["preferences_reset"], events: started }));
  expect(await panel.findByText(reset)).toBeDefined();
  // あとから、別のことが起きた (設定を変えた): 最後に起きたことは替わるが、注意は残る。
  tellAudio(
    audioStatus({
      serial: 3,
      warnings: ["preferences_reset"],
      events: [...started, { serial: 3, kind: "reconfigured" }],
    }),
  );
  expect(await panel.findByText("最後の出来事: 設定を変えました")).toBeDefined();
  expect(panel.getByText(reset)).toBeDefined();
  // 設定ファイルに書けた (アプリが、注意を下ろした)。
  tellAudio(audioStatus({ serial: 4, events: [...started, { serial: 4, kind: "reconfigured" }] }));
  await vi.waitFor(() => {
    expect(panel.queryByText(reset)).toBeNull();
  });
});
