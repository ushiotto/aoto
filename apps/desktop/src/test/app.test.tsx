// 画面全体の主な流れ。Tauri との境界 (src/api.ts) だけを差し替え、ボタンを押して送られる Command を確かめる。
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { App } from "../App";
import { clip, project, track, view } from "./fixtures";

vi.mock(import("../api"));

/** アプリが返す今の状態。dispatch は中身を変えずにこれを返す。 */
function serve(current = view()) {
  vi.mocked(api.getView).mockResolvedValue(current);
  vi.mocked(api.dispatch).mockResolvedValue(current);
  vi.mocked(api.file).mockResolvedValue(current);
  vi.mocked(api.onExternalChange).mockReturnValue(vi.fn<() => void>());
}

/** 最後に送られた Command。 */
const sent = () => vi.mocked(api.dispatch).mock.lastCall?.[0];

async function renderApp() {
  render(<App />);
  await screen.findByRole("heading", { name: "aoto" });
  return userEvent.setup();
}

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
  vi.mocked(api.getView).mockRejectedValue(new Error("no socket"));
  render(<App />);
  expect(await screen.findByText("Error: no socket")).toBeDefined();
});

test("marks the playing clip and shows the file name with its unsaved mark", async () => {
  const playing = track({ clips: [clip({ name: "Riff" }), null], playing: 1 });
  serve(view({ project: project({ tracks: [playing] }), path: "/Users/me/my song.aoto", dirty: true }));
  await renderApp();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip playing");
  expect(screen.getByText("my song.aoto")).toBeDefined();
  expect(screen.getByLabelText("保存していない変更があります")).toBeDefined();
});

test("clicking a clip launches it, opens it in the piano roll and shows the CLI line", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));

  expect(api.dispatch).toHaveBeenCalledExactlyOnceWith({ type: "clip_launch", track: 1, scene: 1 });
  expect(await screen.findByText("$ aoto --live clip-launch 1 1")).toBeDefined();
  expect(screen.getByRole("button", { name: "Bass シーン1 Riff" }).className).toBe("clip selected");
  expect(screen.getByText("Bass › Riff")).toBeDefined();
});

test("clicking an empty slot stops a playing track", async () => {
  serve(view({ project: project({ tracks: [track({ clips: [clip(), null], playing: 1 })] }) }));
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン2 空" }));
  expect(api.dispatch).toHaveBeenCalledExactlyOnceWith({ type: "track_stop", track: 1 });
});

test("clicking an empty slot of a stopped track creates a clip there", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drums シーン2 空" }));
  expect(api.dispatch).toHaveBeenCalledExactlyOnceWith({ type: "clip_set", track: 2, scene: 2, name: "Clip 2" });
});

test("scene buttons launch the whole scene", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Drop2" }));
  expect(api.dispatch).toHaveBeenCalledExactlyOnceWith({ type: "scene_launch", scene: 2 });
});

test("gain steps by 3 dB and the new value is shown hot above 0 dB", async () => {
  const user = await renderApp();
  const louder = view({ project: project({ tracks: [track({ gain_db: 3 })] }) });
  vi.mocked(api.dispatch).mockResolvedValue(louder);

  await user.click(screen.getByRole("button", { name: "Bass のGainを上げる" }));
  expect(api.dispatch).toHaveBeenCalledExactlyOnceWith({ type: "track_set_gain", track: 1, db: 3 });
  expect(await screen.findByText("$ aoto --live track-set-gain 1 3")).toBeDefined();
  const gain = screen.getByRole("button", { name: "Bass のGainを上げる" }).previousElementSibling;
  expect(gain?.textContent).toBe("3");
  expect(gain?.className).toBe("hot");

  await user.click(screen.getByRole("button", { name: "Bass のGainを下げる" }));
  expect(api.dispatch).toHaveBeenLastCalledWith({ type: "track_set_gain", track: 1, db: 0 });
});

test("every control of the track strip sends its own command", async () => {
  const user = await renderApp();

  await user.selectOptions(screen.getByLabelText("Drums の音源"), "hat");
  expect(sent()).toEqual({ type: "track_set_instrument", track: 2, instrument: "hat" });
  await user.selectOptions(screen.getByLabelText("Bass の歪みの種類"), "clip");
  expect(sent()).toEqual({ type: "track_set_distortion", track: 1, distortion: "clip" });
  await user.click(screen.getByRole("button", { name: "Bass のDriveを上げる" }));
  expect(sent()).toEqual({ type: "track_set_drive", track: 1, db: 6 });
  await user.click(screen.getByRole("button", { name: "Bass のビット数を下げる" }));
  expect(sent()).toEqual({ type: "track_set_crush_bits", track: 1, bits: 16 });
  await user.click(screen.getByRole("button", { name: "Bass のクラッシャーのレートを下げる" }));
  expect(sent()).toEqual({ type: "track_set_crush_rate", track: 1, hz: 22050 });
  await user.selectOptions(screen.getByLabelText("Bass のフィルター"), "lowpass");
  expect(sent()).toEqual({ type: "track_set_filter", track: 1, filter: "lowpass" });
  await user.click(screen.getByRole("button", { name: "Bass のカットオフを上げる" }));
  expect(sent()).toEqual({ type: "track_set_cutoff", track: 1, hz: 1260 });
  await user.click(screen.getByRole("button", { name: "Bass のレゾナンスを下げる" }));
  expect(sent()).toEqual({ type: "track_set_resonance", track: 1, amount: 0.4 });
});

test("renaming and removing a track from its header send the commands and show the CLI lines", async () => {
  const user = await renderApp();

  await user.dblClick(screen.getByRole("button", { name: "Drums の名前を変える" }));
  await user.keyboard("Kick 909{Enter}");
  expect(api.dispatch).toHaveBeenCalledExactlyOnceWith({ type: "track_rename", track: 2, name: "Kick 909" });
  expect(await screen.findByText("$ aoto --live track-rename 2 'Kick 909'")).toBeDefined();

  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  expect(api.dispatch).toHaveBeenCalledOnce();
  await user.click(screen.getByRole("button", { name: "Yes" }));
  expect(sent()).toEqual({ type: "track_remove", track: 1 });
  expect(await screen.findByText("$ aoto --live track-remove 1")).toBeDefined();
});

test("removing the track of the open clip closes the piano roll", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  expect(await screen.findByText("Bass › Riff")).toBeDefined();

  await user.click(screen.getByRole("button", { name: "Bass を消す" }));
  await user.click(screen.getByRole("button", { name: "Yes" }));
  expect(await screen.findByText("$ aoto --live track-remove 1")).toBeDefined();
  expect(screen.queryByText("Bass › Riff")).toBeNull();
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
  vi.mocked(api.dispatch).mockRejectedValue("tempo must be between 20 and 999");
  await user.click(screen.getByRole("button", { name: "テンポを上げる" }));

  const error = await screen.findByText("tempo must be between 20 and 999");
  expect(error.className).toBe("error");
  expect(screen.getByText("$ aoto --live tempo-set 121")).toBeDefined();
  expect(screen.getByText("120.00")).toBeDefined();
});

test("changes made from the CLI are drawn and marked as external", async () => {
  await renderApp();
  const notify = vi.mocked(api.onExternalChange).mock.lastCall?.[0];
  const faster = view({ project: project({ tempo: 140 }) });
  notify?.({ view: faster, request: { op: "dispatch", command: { type: "tempo_set", bpm: 140 } } });

  expect(await screen.findByText("140.00")).toBeDefined();
  expect(screen.getByText("$ aoto --live tempo-set 140")).toBeDefined();
  expect(screen.getByText("ok · CLI から")).toBeDefined();
});

test("opening another project from the CLI closes the piano roll", async () => {
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Riff" }));
  expect(await screen.findByText("Bass › Riff")).toBeDefined();

  const notify = vi.mocked(api.onExternalChange).mock.lastCall?.[0];
  notify?.({ view: view({ path: "/tmp/other.aoto" }), request: { op: "open", path: "/tmp/other.aoto" } });
  expect(await screen.findByText("$ aoto --live open /tmp/other.aoto")).toBeDefined();
  expect(screen.queryByText("Bass › Riff")).toBeNull();
});

test("Save on an unsaved project asks where to save, then saves there", async () => {
  vi.mocked(api.pickFileToSave).mockResolvedValue("/Users/me/song.aoto");
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Save" }));

  expect(await screen.findByText("$ aoto --live save /Users/me/song.aoto")).toBeDefined();
  expect(api.pickFileToSave).toHaveBeenCalledExactlyOnceWith(null);
  expect(api.file).toHaveBeenCalledExactlyOnceWith({ op: "save", path: "/Users/me/song.aoto" });
});

test("⌘S saves to the current file and ⌘O opens after confirming unsaved changes", async () => {
  serve(view({ path: "/Users/me/song.aoto", dirty: true }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(true);
  vi.mocked(api.pickFileToOpen).mockResolvedValue("/Users/me/other.aoto");
  const user = await renderApp();

  await user.keyboard("{Meta>}s{/Meta}");
  expect(await screen.findByText("$ aoto --live save")).toBeDefined();
  expect(api.file).toHaveBeenLastCalledWith({ op: "save", path: null });

  await user.keyboard("{Meta>}o{/Meta}");
  expect(await screen.findByText("$ aoto --live open /Users/me/other.aoto")).toBeDefined();
  expect(api.confirmDiscard).toHaveBeenCalledOnce();
  expect(api.file).toHaveBeenLastCalledWith({ op: "open", path: "/Users/me/other.aoto" });
});

test("New keeps the project when the user declines to discard changes", async () => {
  serve(view({ dirty: true }));
  vi.mocked(api.confirmDiscard).mockResolvedValue(false);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "New" }));

  await vi.waitFor(() => {
    expect(api.confirmDiscard).toHaveBeenCalledOnce();
  });
  expect(api.file).not.toHaveBeenCalled();
  expect(within(screen.getByRole("contentinfo")).getByText("$ aoto --live show")).toBeDefined();
});
