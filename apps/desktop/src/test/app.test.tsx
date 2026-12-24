// 画面全体の主な流れ。Tauri との境界 (src/api.ts) だけを差し替え、ボタンを押して送られる Command を確かめる。
import { render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { App } from "../App";
import { answering, external, live, NEXT_DOC, reads, renderApp, requests, seen, sent, serve } from "./appHarness";
import { clip, playing, project, track, view } from "./fixtures";

vi.mock(import("../api"));

/** "Bass" の指し方 (fixtures のトラックの ID)。 */
const BASS = { id: 10 };

beforeEach(() => {
  serve();
});

test("shows loading until the project arrives, then the grid of tracks, clips and scenes", async () => {
  render(<App />);
  expect(screen.getByText("loading…")).toBeDefined();

  await screen.findByRole("heading", { name: "aoto" });
  expect(screen.getByText("120.00")).toBeDefined();
  expect(screen.getByText("未保存")).toBeDefined();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip");
  expect(screen.getByRole("button", { name: "Bass シーン2 空" }).className).toBe("clip empty");
  expect(screen.getByRole("button", { name: "Drums シーン1 空" })).toBeDefined();
  expect(screen.getByRole("button", { name: "Intro1" })).toBeDefined();
  expect(screen.getByRole("button", { name: "Drop2" })).toBeDefined();
  expect(screen.getByText("$ aoto --live show")).toBeDefined();
});

test("shows the error when the project cannot be read", async () => {
  vi.mocked(api.execute).mockResolvedValue({ ok: false, refusal: { kind: "rejected", message: "no socket" } });
  render(<App />);
  expect(await screen.findByText("no socket")).toBeDefined();
});

test("marks the playing clip and shows the file name with its unsaved mark", async () => {
  const bass = track({ clips: [clip({ name: "Riff" }), clip({ id: 51, name: "Fill" })] });
  serve(
    view({
      project: project({ tracks: [bass] }),
      runtime: playing(bass.id, 50),
      path: "/Users/me/my song.aoto",
      dirty: true,
    }),
  );
  await renderApp();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip playing");
  expect(screen.getByRole("button", { name: "Bass シーン2 Fill" }).className).toBe("clip");
  expect(screen.getByText("my song.aoto")).toBeDefined();
  expect(screen.getByLabelText("保存していない変更があります")).toBeDefined();
});

test("clicking a clip launches it, opens it in the piano roll and shows the CLI line", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));

  // 対象は ID で指し (トラック 10、クリップ 50)、見ていた文書と revision を添える。
  expect(requests()).toEqual([
    { op: "dispatch", command: { type: "clip_launch", track: { id: 10 }, scene: { clip: 50 } }, ...seen() },
  ]);
  expect(await screen.findByText(`${live()} clip-launch id:10 clip:50`)).toBeDefined();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip selected");
  expect(screen.getByText("Bass › Riff")).toBeDefined();
});

test("clicking an empty slot stops a playing track", async () => {
  const bass = track({ clips: [clip(), null] });
  serve(view({ project: project({ tracks: [bass] }), runtime: playing(bass.id, 50) }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン2 空" }));
  expect(requests()).toEqual([{ op: "dispatch", command: { type: "track_stop", track: { id: 10 } }, ...seen() }]);
});

test("clicking an empty slot of a stopped track creates a clip there", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drums シーン2 空" }));
  expect(sent()).toEqual({ type: "clip_set", track: { id: 11 }, scene: { id: 2 }, name: "Clip 2" });
  expect(requests()).toHaveLength(1);
});

test("scene buttons launch the whole scene", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drop2" }));
  expect(requests()).toEqual([{ op: "dispatch", command: { type: "scene_launch", scene: { id: 2 } }, ...seen() }]);
});

test("gain steps by 3 dB and the new value is shown hot above 0 dB", async () => {
  const user = await renderApp();
  const louder = project({ tracks: [track({ gain_db: 3 })] });
  // 編集が通るたびに revision が 1 進む。
  answering((_request, current) => ({ project: louder, revision: current.revision + 1 }));

  await user.click(screen.getByRole("button", { name: "Bass のGainを上げる" }));
  // つまみの操作には、ジェスチャーの合言葉が付く (対象と、始めたときの revision)。
  const gain = { type: "track_set_gain", track: { id: 10 } } as const;
  expect(requests()).toEqual([
    { op: "dispatch", command: { ...gain, db: 3 }, ...seen(0), gesture: "track_set_gain:id:10:0" },
  ]);
  expect(await screen.findByText(`${live()} --gesture track_set_gain:id:10:0 track-set-gain id:10 3`)).toBeDefined();
  const shown = screen.getByRole("button", { name: "Bass のGainを上げる" }).previousElementSibling;
  expect(shown?.textContent).toBe("3");
  expect(shown?.className).toBe("hot");

  await user.click(screen.getByRole("button", { name: "Bass のGainを下げる" }));
  // 続けて動かすと、同じ合言葉のまま (アプリは、Undo の 1 段にまとめる)。前提の revision は、前の応答のものに進む。
  expect(requests().at(-1)).toEqual({
    op: "dispatch",
    command: { ...gain, db: 0 },
    ...seen(1),
    gesture: "track_set_gain:id:10:0",
  });

  // ほかの操作をはさむと、ジェスチャーは終わる。次に動かすときは、そのときの revision の合言葉になる。
  answering({ project: louder, revision: 5 });
  await user.click(screen.getByRole("button", { name: "Undo" }));
  expect(requests().at(-1)).toEqual({ op: "dispatch", command: { type: "undo" }, ...seen(2) });
  await screen.findByText(`${live(2)} undo`);
  await user.click(screen.getByRole("button", { name: "Bass のGainを上げる" }));
  expect(requests().at(-1)).toMatchObject({ command: { ...gain, db: 6 }, gesture: "track_set_gain:id:10:5" });
});

test("every control of the track strip sends its own command", async () => {
  const user = await renderApp();

  await user.selectOptions(screen.getByLabelText("Drums の音源"), "hat");
  expect(sent()).toEqual({ type: "track_set_instrument", track: { id: 11 }, instrument: "hat" });
  await user.selectOptions(screen.getByLabelText("Bass の歪みの種類"), "clip");
  expect(sent()).toEqual({ type: "track_set_distortion", track: BASS, distortion: "clip" });
  await user.click(screen.getByRole("button", { name: "Bass のDriveを上げる" }));
  expect(sent()).toEqual({ type: "track_set_drive", track: BASS, db: 6 });
  await user.click(screen.getByRole("button", { name: "Bass のビット数を下げる" }));
  expect(sent()).toEqual({ type: "track_set_crush_bits", track: BASS, bits: 16 });
  await user.click(screen.getByRole("button", { name: "Bass のクラッシャーのレートを下げる" }));
  expect(sent()).toEqual({ type: "track_set_crush_rate", track: BASS, hz: 22050 });
  await user.selectOptions(screen.getByLabelText("Bass のフィルター"), "lowpass");
  expect(sent()).toEqual({ type: "track_set_filter", track: BASS, filter: "lowpass" });
  await user.click(screen.getByRole("button", { name: "Bass のカットオフを上げる" }));
  expect(sent()).toEqual({ type: "track_set_cutoff", track: BASS, hz: 1260 });
  await user.click(screen.getByRole("button", { name: "Bass のレゾナンスを下げる" }));
  expect(sent()).toEqual({ type: "track_set_resonance", track: BASS, amount: 0.4 });
});

test("renaming and removing a track from its header send the commands and show the CLI lines", async () => {
  const user = await renderApp();

  await user.dblClick(screen.getByRole("button", { name: "Drums の名前を変える" }));
  await user.keyboard("Kick 909{Enter}");
  expect(requests()).toEqual([
    { op: "dispatch", command: { type: "track_rename", track: { id: 11 }, name: "Kick 909" }, ...seen() },
  ]);
  expect(await screen.findByText(`${live()} track-rename id:11 'Kick 909'`)).toBeDefined();

  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  expect(requests()).toHaveLength(1);
  await user.click(screen.getByRole("button", { name: "Yes" }));
  expect(sent()).toEqual({ type: "track_remove", track: BASS });
  expect(await screen.findByText(`${live()} track-remove id:10`)).toBeDefined();
});

test("removing the track of the open clip closes the piano roll", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  expect(await screen.findByText("Bass › Riff")).toBeDefined();

  // アプリが Bass を消した表示を返す。開いていたクリップのトラックがなくなったので、ピアノロールは閉じる。
  answering({ project: project({ tracks: [track({ id: 11, name: "Drums", clips: [clip({ id: 51 }), null] })] }) });
  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  await user.click(screen.getByRole("button", { name: "Yes" }));
  expect(await screen.findByText(`${live()} track-remove id:10`)).toBeDefined();
  // 同じ位置に来たトラックのクリップを、開いていることにしない。
  expect(screen.queryByText(/›/u)).toBeNull();
  expect(screen.getByRole("button", { name: "Drums シーン1 Clip 1" }).className).toBe("clip");
});

test("the top bar changes tempo, history, tracks and scenes", async () => {
  const user = await renderApp();

  await user.click(screen.getByRole("button", { name: "テンポを上げる" }));
  expect(sent()).toEqual({ type: "tempo_set", bpm: 121 });
  await user.click(screen.getByRole("button", { name: "テンポを下げる" }));
  expect(sent()).toEqual({ type: "tempo_set", bpm: 119 });
  await user.click(screen.getByRole("button", { name: "Undo" }));
  expect(sent()).toEqual({ type: "undo" });
  await user.click(screen.getByRole("button", { name: "Redo" }));
  expect(sent()).toEqual({ type: "redo" });
  await user.click(screen.getByRole("button", { name: "+ Track" }));
  expect(sent()).toEqual({ type: "track_add", name: "Track 3" });
  await user.click(screen.getByRole("button", { name: "+ Scene" }));
  expect(sent()).toEqual({ type: "scene_add", name: "Scene 3" });
});

test("a rejected command leaves the project as it was and shows the error", async () => {
  const user = await renderApp();
  answering({ kind: "rejected", message: "tempo must be between 20 and 999" });
  await user.click(screen.getByRole("button", { name: "テンポを上げる" }));

  const error = await screen.findByText("tempo must be between 20 and 999");
  expect(error.classList.contains("error")).toBe(true);
  expect(screen.getByText(`${live()} --gesture tempo:0 tempo-set 121`)).toBeDefined();
  expect(screen.getByText("120.00")).toBeDefined();
  // 断られただけなら、読み直さない (起動時の 1 回だけ)。
  expect(reads()).toBe(1);
});

test("changes made from the CLI are drawn and marked as external", async () => {
  await renderApp();
  external({ project: project({ tempo: 140 }) }, { op: "dispatch", command: { type: "tempo_set", bpm: 140 } });

  expect(await screen.findByText("140.00")).toBeDefined();
  expect(screen.getByText("$ aoto --live tempo-set 140")).toBeDefined();
  expect(screen.getByText("ok · CLI から")).toBeDefined();
});

test("opening another project from the CLI closes the piano roll", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  expect(await screen.findByText("Bass › Riff")).toBeDefined();

  // 開いた先にも同じ ID のトラックとクリップがあるが、別の文書のもの。開いていることにしない。
  external({ document: NEXT_DOC, path: "/tmp/other.aoto" }, { op: "open", path: "/tmp/other.aoto" });
  expect(await screen.findByText("$ aoto --live open /tmp/other.aoto")).toBeDefined();
  expect(screen.queryByText("Bass › Riff")).toBeNull();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip");
});
