// 画面全体の主な流れ。Tauri との境界 (src/api.ts) だけを差し替え、ボタンを押して送られる Command を確かめる。
import { render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { App } from "../App";
import { answering, external, live, NEXT_DOC, own, reads, renderApp, requests, seen, sent, serve } from "./appHarness";
import { clip, playing, project, track, view, playhead, slotState } from "./fixtures";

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
  expect(screen.getByRole("button", { name: "Intro" })).toBeDefined();
  expect(screen.getByRole("button", { name: "Drop" })).toBeDefined();
  expect(screen.getByText("$ aoto --live show")).toBeDefined();
});

test("shows the error when the project cannot be read", async () => {
  vi.mocked(api.execute).mockResolvedValue({ ok: false, refusal: { kind: "rejected", message: "no socket" } });
  render(<App />);
  expect(await screen.findByTitle("no socket")).toBeDefined();
});

test("marks the playing clip and shows the file name with its unsaved mark", async () => {
  const bass = track({ clips: [clip({ name: "Riff" }), clip({ id: 51, name: "Fill" })] });
  serve(
    view({
      project: project({ tracks: [bass] }),
      ...playing(bass.id, 50),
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
  expect(await screen.findByText(live("clip-launch id:10 clip:50"))).toBeDefined();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip selected");
  expect(screen.getByText("Bass › Riff")).toBeDefined();
});

test("clicking an empty slot stops a playing track", async () => {
  const bass = track({ clips: [clip(), null] });
  serve(view({ project: project({ tracks: [bass] }), ...playing(bass.id, 50) }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン2 空" }));
  expect(requests()).toEqual([{ op: "dispatch", command: { type: "track_stop", track: { id: 10 } }, ...seen() }]);
});

test("a slot shows whether its clip waits, plays or is about to stop, and moves only with the song", async () => {
  const bass = track({ clips: [clip({ name: "Riff" }), clip({ id: 51, name: "Fill" })] });
  const slots = [slotState(10, 50, "stopping"), slotState(10, 51, "queued")];
  serve(view({ project: project({ tracks: [bass] }), playhead: playhead({ rolling: true, slots }) }));
  await renderApp();
  const riff = screen.getByRole("button", { name: "Bass シーン1 Riff" });
  const fill = screen.getByRole("button", { name: "Bass シーン2 Fill" });
  expect([riff.className, fill.className]).toEqual(["clip stopping moving", "clip queued moving"]);
  expect([riff.title, fill.title]).toEqual([
    "Riff — 次の境界で止まる — クリックで起動して開く",
    "Fill — 次の境界で始まる — クリックで起動して開く",
  ]);
});

test("clicking an empty slot of a track that already waits to stop stops it now", async () => {
  const bass = track({ clips: [clip(), null] });
  const slots = [slotState(10, 50, "stopping")];
  serve(view({ project: project({ tracks: [bass] }), playhead: playhead({ slots }) }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン2 空" }));
  expect(sent()).toEqual({ type: "track_stop_now", track: { id: 10 } });
});

const CREATED = { type: "clip_set", track: { id: 11 }, scene: { id: 2 }, name: "Clip 2" };

test("one press on an empty slot of an idle track does nothing; a double click creates a clip there", async () => {
  const user = await renderApp();
  const slot = screen.getByRole("button", { name: "Drums シーン2 空" });
  await user.click(slot);
  expect(requests()).toEqual([]);
  // 選ぶとピアノロールが開け閉めされ、行がずれて、2 打めが隣のスロットに当たる。
  expect(slot.className).toBe("clip empty");
  expect(slot.title).toContain("ダブルクリック");
  expect(slot.title).toContain("⇧⌘M");
  // キーで押すのも、1 度押すのと同じ。
  await user.keyboard("{Enter}{Enter} ");
  expect(requests()).toEqual([]);
  await user.dblClick(slot);
  expect(sent()).toEqual(CREATED);
  expect(requests()).toHaveLength(1);
  expect(slot.className).toBe("clip empty selected");
});

test("the key creates a clip in the selected empty slot", async () => {
  const user = await renderApp();
  screen.getByRole("main").focus();
  // 左上から、右へ、下へ。
  await user.keyboard("{ArrowDown}{ArrowRight}{ArrowDown}");
  expect(screen.getByRole("button", { name: "Drums シーン2 空" }).className).toBe("clip empty selected");
  await user.keyboard("{Meta>}{Shift>}m{/Shift}{/Meta}");
  expect(sent()).toEqual(CREATED);
  expect(requests()).toHaveLength(1);
});

test("hitting an empty slot again and again to stop a track never creates a clip, even once it is silent", async () => {
  const bass = track({ clips: [clip(), null] });
  serve(view({ project: project({ tracks: [bass] }), ...playing(bass.id, 50) }));
  const user = await renderApp();
  // 1 打めの答えで、もう止まっている (境界を待たない設定)。
  answering(() => ({ playhead: playhead() }));
  await user.tripleClick(screen.getByRole("button", { name: "Bass シーン2 空" }));
  expect(requests()[0]).toMatchObject({ command: { type: "track_stop" } });
  expect(JSON.stringify(requests())).not.toContain("clip_set");
});

test("scene buttons launch the whole scene", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drop" }));
  expect(requests()).toEqual([{ op: "dispatch", command: { type: "scene_launch", scene: { id: 2 } }, ...seen() }]);
});

test("renaming and removing a track from its header send the commands and show the CLI lines", async () => {
  const user = await renderApp();

  await user.dblClick(screen.getByRole("button", { name: "Drums の名前を変える" }));
  await user.keyboard("Kick 909{Enter}");
  expect(requests()).toEqual([
    { op: "dispatch", command: { type: "track_rename", track: { id: 11 }, name: "Kick 909" }, ...seen() },
  ]);
  expect(await screen.findByText(live("track-rename id:11 'Kick 909'"))).toBeDefined();

  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  expect(requests()).toHaveLength(1);
  await user.click(screen.getByRole("button", { name: "Yes" }));
  expect(sent()).toEqual({ type: "track_remove", track: BASS });
  expect(await screen.findByText(live("track-remove id:10"))).toBeDefined();
});

test("removing the track of the open clip closes the piano roll", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  expect(await screen.findByText("Bass › Riff")).toBeDefined();

  // アプリが Bass を消した表示を返す。開いていたクリップのトラックがなくなったので、ピアノロールは閉じる。
  answering({ project: project({ tracks: [track({ id: 11, name: "Drums", clips: [clip({ id: 51 }), null] })] }) });
  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  await user.click(screen.getByRole("button", { name: "Yes" }));
  expect(await screen.findByText(live("track-remove id:10"))).toBeDefined();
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

  const error = await screen.findByTitle("tempo must be between 20 and 999");
  expect(error.classList.contains("error")).toBe(true);
  expect(screen.getByText(live("tempo-set 121", 0, own("tempo:0")))).toBeDefined();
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
