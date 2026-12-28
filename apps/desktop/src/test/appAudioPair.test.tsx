// 音声の設定の欄の、出力チャンネルの組 (#91)。Tauri との境界 (src/api.ts) だけを差し替え、送られる依頼と、出る行を確かめる。
import { fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import {
  answering,
  askToClose,
  audioBecomes,
  holdNextAnswer,
  renderApp,
  requests,
  serve,
  tellAudio,
} from "./appHarness";
import { settled } from "./chainHarness";
import { audioDevice, audioReport, audioStatus, view } from "./fixtures";

vi.mock(import("../api"));

type Pair = ReturnType<typeof audioStatus>["settings"]["pair"];

/** 動いている流れ。 */
const RUNNING = { device: "mock:a", name: "Speakers", follows_default: true, sample_rate: 48_000, buffer_frames: 512 };
/** `channels` チャンネルの既定のデバイスで、`chosen` を選んであり、`actual` に出ている状態。 */
const on = (channels: number, chosen: Pair, serial = 1, actual: Pair = chosen) => {
  const status = audioStatus({ serial, events: [{ serial, kind: "reconfigured" }] });
  return audioReport(
    { ...status, settings: { ...status.settings, pair: chosen }, stream: { ...RUNNING, channels, pair: actual } },
    [audioDevice({ is_default: true, channels })],
  );
};
const REST = { op: "audio_set", device: "default", sample_rate: "default", buffer: "default" };

beforeEach(() => {
  serve(view({ dirty: true, path: "/Users/me/song.aoto" }), on(8, "1/2"));
});

const selector = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "出力チャンネル", hidden: true });
const labels = () => Array.from(selector().options, (option) => option.textContent);

async function openPreferences() {
  const user = await renderApp();
  await screen.findByText("audio 48k");
  await user.click(screen.getByRole("button", { name: "音声の設定" }));
  return { user, panel: within(screen.getByRole("region", { name: "音声の設定" })) };
}

test("choosing a pair sends one audio-set, shows its CLI line, and the panel shows the pair in use", async () => {
  const { user, panel } = await openPreferences();
  await vi.waitFor(() => {
    expect(labels()).toEqual(["1/2", "3/4", "5/6", "7/8"]);
  });
  answering({ audio: on(8, "5/6", 2) });
  await user.selectOptions(selector(), "5/6");
  expect(requests()).toEqual([{ ...REST, pair: "5/6" }]);
  expect(
    await screen.findByText(
      "$ aoto --live audio-set --device default --sample-rate default --buffer default --channels 5/6",
    ),
  ).toBeDefined();
  expect(selector().value).toBe("5/6");
  expect(panel.getByRole("status").textContent).toContain("8 ch · 出力 5/6");
});

test("a two-channel device leaves nothing to choose and says why, also when the chosen pair is gone", async () => {
  serve(view(), on(2, "1/2"));
  const { panel } = await openPreferences();
  await vi.waitFor(() => {
    expect(selector()).toHaveProperty("disabled", true);
    expect(panel.getByText("2 ch なので 1/2 だけ").id).toBe(selector().getAttribute("aria-describedby"));
  });
  // 3/4 を選んであるデバイスから、2 チャンネルのデバイスへ移った。
  audioBecomes(on(2, "3/4", 2, "1/2"));
  await vi.waitFor(() => {
    expect(labels()).toEqual(["1/2", "3/4 (いまは無い)"]);
  });
  expect(selector()).toHaveProperty("disabled", true);
  expect(panel.getByRole("status").textContent).toContain("出力 1/2 (選択は 3/4)");
  // 組のあるデバイスが戻った。
  audioBecomes(on(4, "3/4", 3));
  await vi.waitFor(() => {
    expect(selector()).toHaveProperty("disabled", false);
  });
  expect(labels()).toEqual(["1/2", "3/4"]);
  expect(panel.getByRole("status").textContent).toContain("4 ch · 出力 3/4");
  expect(requests()).toEqual([]);
});

test("a pair refused because the list was old changes nothing, and the list is read again", async () => {
  const { user } = await openPreferences();
  audioBecomes(on(4, "1/2"), false);
  answering({ kind: "audio", message: "no output channels 7/8" });
  await user.selectOptions(selector(), "7/8");
  expect(await screen.findByText("no output channels 7/8")).toBeDefined();
  await vi.waitFor(() => {
    expect(labels()).toEqual(["1/2", "3/4"]);
  });
  expect(selector().value).toBe("1/2");
});

test("an answer that arrives after newer news does not bring its pair back", async () => {
  const { user, panel } = await openPreferences();
  answering({ audio: on(8, "3/4", 2) });
  const deliver = holdNextAnswer();
  await user.selectOptions(selector(), "3/4");
  // 答えが届く前に、CLI が 7/8 にした (その知らせのほうが新しい)。
  tellAudio(on(8, "7/8", 3).status);
  await vi.waitFor(() => {
    expect(selector().value).toBe("7/8");
  });
  deliver();
  // 画面が答えを採り終えるまで (同じ行は、答えを待つあいだにも出る)。
  await settled();
  expect(await screen.findByText(/--channels 3\/4$/u)).toBeDefined();
  expect(selector().value).toBe("7/8");
  expect(panel.getByRole("status").textContent).toContain("出力 7/8");
});

// 設定の依頼は、いつも 4 項目とも運ぶ。答えを待つあいだに続けて選んだとき、押したときの画面の値から作ると、
// 前に選んだばかりの組を、古い組で上書きする。
test("a choice made before the answer to the one before it keeps what that one chose", async () => {
  const { user } = await openPreferences();
  await vi.waitFor(() => {
    expect(labels()).toEqual(["1/2", "3/4", "5/6", "7/8"]);
  });
  answering({ audio: on(8, "5/6", 2) });
  const deliver = holdNextAnswer();
  await user.selectOptions(selector(), "5/6");
  await user.selectOptions(screen.getByRole("combobox", { name: "バッファ" }), "256 フレーム");
  expect(requests()).toEqual([{ ...REST, pair: "5/6" }]);
  deliver();
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(2);
  });
  expect(requests().at(-1)).toEqual({ ...REST, buffer: { frames: 256 }, pair: "5/6" });
});

test("a choice waiting its turn keeps the pair the CLI chose meanwhile", async () => {
  const { user } = await openPreferences();
  await vi.waitFor(() => {
    expect(selector()).toHaveProperty("disabled", false);
  });
  answering({ audio: on(8, "3/4", 2) });
  const deliver = holdNextAnswer();
  await user.selectOptions(selector(), "3/4");
  await user.selectOptions(screen.getByRole("combobox", { name: "バッファ" }), "256 フレーム");
  tellAudio(on(8, "7/8", 3).status);
  deliver();
  await vi.waitFor(() => {
    expect(requests()).toHaveLength(2);
  });
  expect(requests().at(-1)).toEqual({ ...REST, buffer: { frames: 256 }, pair: "7/8" });
});

const RETURNS = [
  ["the close confirmation", "保存していない変更があります", askToClose],
  [
    "a save conflict",
    "ファイルが、ほかで書き換えられています",
    () => fireEvent.keyDown(document.body, { key: "s", metaKey: true }),
  ],
] as const;

// #97 からの持ち越し: 選んでいる途中にダイアログが割り込んでも、閉じたあと、フォーカスは選ぶ欄へ戻る。
test.each(RETURNS)(
  "%s that interrupts the choice gives the focus back to the selector",
  async (_name, title, interrupt) => {
    const { user } = await openPreferences();
    await vi.waitFor(() => {
      expect(selector()).toHaveProperty("disabled", false);
    });
    selector().focus();
    answering({ kind: "conflict", message: "the file changed", found: { bytes: 1, sha256: "a".repeat(64) } });
    interrupt();
    const dialog = await screen.findByRole("alertdialog", { name: title });
    expect(document.activeElement).not.toBe(selector());
    // 出ているあいだに、音声の状態が変わって描き直されても。
    tellAudio(on(8, "3/4", 2).status);
    await user.click(within(dialog).getByRole("button", { name: "キャンセル" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(document.activeElement).toBe(selector());
    expect(selector().value).toBe("3/4");
    expect(requests().filter((request) => request.op === "audio_set")).toEqual([]);
    // そのまま、選び続けられる。
    answering({});
    await user.selectOptions(selector(), "5/6");
    expect(requests().at(-1)).toEqual({ ...REST, pair: "5/6" });
  },
);
