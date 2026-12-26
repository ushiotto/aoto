// サンプラーと音声ファイルの操作は、押したときに見ていたもの (文書・音源・音・ハンドル) にだけ効く。
import { act, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import type { Project, Request, View } from "../types";
import { answering, external, NEXT_DOC, renderApp, requests, sent, serve } from "./appHarness";
import { down, hold, move, settled, turnsSent, up } from "./chainHarness";
import { track, view } from "./fixtures";
import { asset, samplerDevice } from "./samplerFixture";
import { face, grip, KICK, openSampler, samplerApp, song } from "./samplerHarness";

vi.mock(import("../api"));

const list = () => within(face().getByRole("list", { name: "プロジェクトの音声ファイル" }));
const dialog = () => within(screen.getByRole("alertdialog", { name: "音声ファイル" }));
const bar = () => within(screen.getByRole("contentinfo"));
const pick = (user: { click: (element: Element) => Promise<void> }, name: string) =>
  user.click(face().getByRole("button", { name }));

/** 同じ中身の音声ファイルが 2 つある (`pad.wav` は `kick.wav` の写し)。 */
const TWINS = (sample: number | null): Project => ({ ...song(sample), assets: [KICK, asset(41, "pad.wav", "aa")] });

/** サンプラーに替える前の、Bass の中身 (音の選択は、残っている)。 */
const SAW: Project = {
  ...song(),
  tracks: [track({ devices: [{ ...samplerDevice(40), instrument: "saw" }] })],
};

/** Undo は `before` に戻し、ほかは {@link samplerApp} のとおりに答えるアプリ役。 */
const undoingTo = (before: Project) => (request: Request, current: View) =>
  request.op === "dispatch" && request.command.type === "undo"
    ? { project: before, revision: current.revision + 1 }
    : samplerApp(request, current);

/** 画面に知らせが届く前に、CLI が、同じ中身の別の文書を開いた。 */
const openCopy = () => external({ document: NEXT_DOC, revision: 0 }, { op: "open", path: "/tmp/copy.aoto" }, false);

beforeEach(() => {
  vi.mocked(api.pickAudioFile).mockReset().mockResolvedValue("/tmp/found.wav");
});

test.each(["kick.wav を探す", "kick.wav を差し替える", "中身を確かめる"])(
  "'%s' pressed in one document does nothing to the copy opened meanwhile, not even ask for a file",
  async (name) => {
    serve(view({ project: song(), asset_files: [{ asset: 40, file: "40.wav", state: "missing", checked: "length" }] }));
    const user = await renderApp();
    await user.click(screen.getByRole("button", { name: "使えない音声ファイル 1 件" }));
    openCopy();
    await user.click(dialog().getByRole("button", { name }));
    await settled();
    expect(api.pickAudioFile).not.toHaveBeenCalled();
    expect(requests()).toEqual([]);
    // 一覧は、文書が替わって閉じている。理由は、下の帯に出る。
    expect(bar().getByText(/別の文書に替わりました/u)).toBeDefined();
  },
);

test("an arrow on a place pressed before an undo lands does not move the place in the sound it brings back", async () => {
  const user = await openSampler();
  answering(undoingTo(song(41, { smp_start: 0.5 })));
  const deliver = hold();
  await user.click(screen.getByRole("button", { name: "Undo" }));
  grip("始点").focus();
  await user.keyboard("{ArrowRight}");
  await deliver();
  expect(requests()).toMatchObject([{ command: { type: "undo" } }]);
});

test("importing, too, belongs to the document in which it was pressed", async () => {
  const user = await openSampler();
  await pick(user, "音を選ぶ…");
  openCopy();
  await pick(user, "取り込む…");
  await settled();
  expect(api.pickAudioFile).not.toHaveBeenCalled();
  expect(requests()).toEqual([]);
  expect(bar().getByText(/別の文書に替わりました/u)).toBeDefined();
});

test("why something failed in one document is not said in the next one", async () => {
  const user = await openSampler();
  await pick(user, "音を選ぶ…");
  answering({ kind: "rejected", message: "not a WAV" });
  await pick(user, "取り込む…");
  await settled();
  expect(face().getByRole("alert").textContent).toBe("not a WAV");
  act(() => {
    external({ document: NEXT_DOC, revision: 0 }, { op: "open", path: "/tmp/copy.aoto" });
  });
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  expect(face().queryByRole("alert")).toBeNull();
});

test("a sound chosen behind an undo that brings the old instrument back is not sent", async () => {
  const user = await openSampler();
  answering(undoingTo(SAW));
  await pick(user, "音を選ぶ…");
  const deliver = hold();
  await user.click(screen.getByRole("button", { name: "Undo" }));
  await user.click(list().getByRole("button", { name: /pad\.wav/u }));
  await deliver();
  expect(requests()).toHaveLength(1);
  expect(sent()).toEqual({ type: "undo" });
});

test("a file with the same content is another sound: clearing or moving the old one does not touch it", async () => {
  const user = await openSampler({ project: TWINS(40) });
  await pick(user, "音を選ぶ…");
  const deliver = hold();
  await user.click(list().getByRole("button", { name: /pad\.wav/u }));
  await pick(user, "外す");
  const start = grip("始点");
  down(start, 0);
  move(start, 60);
  await deliver();
  expect(requests()).toHaveLength(1);
  expect(sent()).toMatchObject({ type: "track_set_sample", asset: { id: 41 } });
  move(start, 90);
  up(start, 90);
  await settled();
  expect(requests()).toHaveLength(1);
});

test("a handle that disappears while held ends its drag; the next drag writes only its own value", async () => {
  const looped = { smp_loop: "enabled", smp_loop_start: 0.5 } as const;
  await openSampler({ project: song(40, looped) });
  const held = grip("ループの始点");
  const released = vi.spyOn(held, "releasePointerCapture");
  down(held, 150);
  act(() => {
    external({ revision: 1, project: song(40, { ...looped, smp_loop: "disabled" }) }, { op: "show" });
  });
  expect(held.isConnected).toBe(false);
  expect(released).toHaveBeenCalledWith(5);
  const start = grip("始点");
  down(start, 0);
  move(start, 60);
  up(start, 60);
  await settled();
  expect(turnsSent().map(({ values }) => values)).toEqual(["smp_start=0.2"]);
});
