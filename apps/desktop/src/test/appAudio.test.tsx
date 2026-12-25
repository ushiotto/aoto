// 音声の設定の欄と、下の帯の音声の状態。Tauri との境界 (src/api.ts) だけを差し替え、送られる依頼と、出る行を確かめる。
import { screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import {
  answering,
  audioAsked,
  audioBecomes,
  audioReads,
  listingFails,
  renderApp,
  requests,
  serve,
  tellAudio,
} from "./appHarness";
import { audioDevice, audioLost, audioReport, audioStatus, view } from "./fixtures";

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

test("the status bar shows the audio state, and the panel is closed until asked for", async () => {
  await renderApp();
  expect((await screen.findByText("audio 48k")).title).toBe("動作中 · Speakers · 48000 Hz · 2 ch · 512 フレーム");
  expect(screen.queryByRole("region", { name: "音声の設定" })).toBeNull();
  expect(indicator().getAttribute("aria-expanded")).toBe("false");
  // 起動時に読むのは、状態だけ (デバイスは調べない)。何も変える依頼は送らず、下の帯の行も変わらない。
  expect(audioAsked()).toEqual(["audio_status"]);
  expect(requests()).toEqual([]);
  expect(screen.getByText("$ aoto --live show")).toBeDefined();
});

test("the panel shows the settings from the device list and each choice sends one audio-set", async () => {
  const { user, panel } = await openPreferences();
  expect(indicator().getAttribute("aria-expanded")).toBe("true");
  // 一覧を読むのは、開いたとき (起動したときに読むのは、状態だけ)。
  expect(audioReads()).toBe(1);
  const device = panel.getByRole("combobox", { name: "出力デバイス" });
  expect(
    within(device)
      .getAllByRole("option")
      .map((option) => option.textContent),
  ).toEqual(["Speakers (既定)", "Interface"]);
  expect(panel.getByRole("button", { name: "既定についていく" }).getAttribute("aria-pressed")).toBe("true");
  expect(panel.getByRole("status").textContent).toContain("動作中 · Speakers · 48000 Hz");
  expect(panel.getByRole("status").textContent).toContain("xruns 0");

  // サンプルレートを選ぶ: 依頼 1 つ。前提 (文書と revision) は付かない。通ると、答えの状態が出る。
  const faster = audioStatus({
    serial: 2,
    settings: { device: "default", sample_rate: { hz: 96_000 }, buffer: "default" },
    events: [{ serial: 2, kind: "reconfigured" }],
  });
  answering({ audio: { status: faster } });
  await user.selectOptions(panel.getByRole("combobox", { name: "サンプルレート" }), "96000 Hz");
  // 依頼は、いつも 3 項目とも運ぶ。下の帯の行も、その依頼そのもの。
  expect(requests()).toEqual([{ op: "audio_set", device: "default", sample_rate: { hz: 96_000 }, buffer: "default" }]);
  expect(
    await screen.findByText("$ aoto --live audio-set --device default --sample-rate 96000 --buffer default"),
  ).toBeDefined();
  expect(panel.getByRole("combobox", { name: "サンプルレート" })).toHaveProperty("value", "96000");
  expect(panel.getByRole("status").textContent).toContain("設定を変えました");

  await user.selectOptions(panel.getByRole("combobox", { name: "バッファ" }), "256 フレーム");
  expect(requests().at(-1)).toEqual({
    op: "audio_set",
    device: "default",
    sample_rate: { hz: 96_000 },
    buffer: { frames: 256 },
  });
  expect(
    await screen.findByText("$ aoto --live audio-set --device default --sample-rate 96000 --buffer 256"),
  ).toBeDefined();

  // デバイスを選ぶと、そのデバイスに固定する。
  await user.selectOptions(device, "Interface");
  expect(requests().at(-1)).toEqual({
    op: "audio_set",
    device: { id: "mock:b" },
    sample_rate: { hz: 96_000 },
    buffer: "default",
  });
  expect(
    await screen.findByText("$ aoto --live audio-set --device mock:b --sample-rate 96000 --buffer default"),
  ).toBeDefined();
});

// レビュー (#90): 固定した B (96 kHz) が抜かれ、48 kHz だけの A が残ると、画面からは戻せなかった。
test("a device that does not take the chosen rate is reached in one request, back to its defaults", async () => {
  const stuck = {
    ...audioLost(),
    settings: { device: { id: "mock:b" }, sample_rate: { hz: 96_000 }, buffer: { frames: 128 } },
  } satisfies ReturnType<typeof audioLost>;
  serve(view(), audioReport(stuck, [audioDevice({ is_default: true, sample_rates: [48_000], buffer_frames: null })]));
  const user = await renderApp();
  await screen.findByText("audio ✕");
  await user.click(indicator());
  const panel = within(screen.getByRole("region", { name: "音声の設定" }));
  await user.selectOptions(panel.getByRole("combobox", { name: "出力デバイス" }), "Speakers (既定)");
  expect(requests()).toEqual([
    { op: "audio_set", device: { id: "mock:a" }, sample_rate: "default", buffer: "default" },
  ]);
  expect(
    await screen.findByText("$ aoto --live audio-set --device mock:a --sample-rate default --buffer default"),
  ).toBeDefined();
});

test("the follow-default toggle and restart are one request each", async () => {
  const { user, panel } = await openPreferences();
  const fixed = audioStatus({
    serial: 2,
    settings: { device: { id: "mock:a" }, sample_rate: "default", buffer: "default" },
  });
  answering({ audio: { status: fixed } });
  await user.click(panel.getByRole("button", { name: "既定についていく" }));
  expect(requests()).toEqual([
    { op: "audio_set", device: { id: "mock:a" }, sample_rate: "default", buffer: "default" },
  ]);
  expect(
    await screen.findByText("$ aoto --live audio-set --device mock:a --sample-rate default --buffer default"),
  ).toBeDefined();
  expect(panel.getByRole("button", { name: "既定についていく" }).getAttribute("aria-pressed")).toBe("false");

  await user.click(panel.getByRole("button", { name: "既定についていく" }));
  expect(requests().at(-1)).toEqual({ op: "audio_set", device: "default", sample_rate: "default", buffer: "default" });

  await user.click(panel.getByRole("button", { name: "Restart" }));
  expect(requests().at(-1)).toEqual({ op: "audio_restart" });
  expect(await screen.findByText("$ aoto --live audio-restart")).toBeDefined();

  await user.click(panel.getByRole("button", { name: "音声の設定を閉じる" }));
  expect(screen.queryByRole("region", { name: "音声の設定" })).toBeNull();
});

test("a refused setting shows why next to its line, changes nothing, and the list is read again", async () => {
  const { user, panel } = await openPreferences();
  // 一覧を見たあとで、デバイスが抜かれた。
  audioBecomes(audioReport(audioStatus(), [audioDevice({ is_default: true })]), false);
  answering({ kind: "audio", message: 'there is no output device "mock:b"' });
  const reads = audioReads();
  await user.selectOptions(panel.getByRole("combobox", { name: "出力デバイス" }), "Interface");
  expect(await screen.findByText('there is no output device "mock:b"')).toBeDefined();
  expect(
    screen.getByText("$ aoto --live audio-set --device mock:b --sample-rate default --buffer default"),
  ).toBeDefined();
  // 読み直した一覧には、もう無い。設定は、変わっていない。
  await vi.waitFor(() => {
    expect(audioReads()).toBe(reads + 1);
  });
  await vi.waitFor(() => {
    expect(within(panel.getByRole("combobox", { name: "出力デバイス" })).getAllByRole("option")).toHaveLength(1);
  });
  expect(panel.getByRole("combobox", { name: "出力デバイス" })).toHaveProperty("value", "mock:a");
});

test("what the app reports by itself reaches the indicator and the open panel", async () => {
  const { panel } = await openPreferences();
  const reads = audioReads();
  // デバイスがいなくなった (アプリが知らせてくる。依頼は送っていない)。
  audioBecomes(audioReport(audioLost(), []));
  expect(await screen.findByText("audio ✕")).toBeDefined();
  expect(indicator().className).toContain("silent");
  expect(panel.getByRole("status").textContent).toContain("失敗: デバイスが見つかりません · 開き直し 2/6");
  expect(panel.getByRole("status").textContent).toContain("xruns 3");
  expect(panel.getByRole("status").textContent).toContain("デバイスがいなくなりました");
  // 欄を開いているあいだは、一覧も読み直す。固定してあったデバイスは、見つからないものとして残る。
  await vi.waitFor(() => {
    expect(audioReads()).toBe(reads + 1);
  });
  expect(await panel.findByRole("option", { name: "mock:b (見つかりません)" })).toBeDefined();
  expect(requests()).toEqual([]);

  // 遅れて届いた古い状態では、戻らない。
  tellAudio(audioStatus({ serial: 1 }));
  expect(screen.getByText("audio ✕")).toBeDefined();
  // 立て直した。
  tellAudio(audioStatus({ serial: 3, events: [{ serial: 3, kind: "recovered" }] }));
  expect(await screen.findByText("audio 48k")).toBeDefined();
  expect(panel.getByRole("status").textContent).toContain("立て直しました");
});

test("audio settings stay when the document is replaced, and never ride on a project request", async () => {
  const { user, panel } = await openPreferences();
  answering({ document: "00000000000000a1.1", revision: 0 });
  await user.click(screen.getByRole("button", { name: "New" }));
  expect(await screen.findByText(/^\$ aoto --live new /u)).toBeDefined();
  // 別の文書になっても、欄は開いたまま、状態もそのまま。音声を読み直しもしない (起動時の状態と、欄を開いたときの一覧だけ)。
  expect(audioAsked()).toEqual(["audio_status", "audio_devices"]);
  expect(screen.getByRole("region", { name: "音声の設定" })).toBeDefined();
  expect(screen.getByText("audio 48k")).toBeDefined();
  await user.click(within(screen.getByRole("region", { name: "音声の設定" })).getByRole("button", { name: "Restart" }));
  expect(requests().at(-1)).toEqual({ op: "audio_restart" });
  expect(panel).toBeDefined();
  expect(view().audio).toBeUndefined();
});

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
