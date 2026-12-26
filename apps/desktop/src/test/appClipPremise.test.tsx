// オーディオクリップの操作は、押したときに見ていたもの (文書・スロット・クリップ・音・ハンドル) にだけ効く。
import { act, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { external, NEXT_DOC, answering, requests, sent, strictly } from "./appHarness";
import { down, hold, move, settled, up } from "./chainHarness";
import { audioClip, BREAK } from "./clipFixtures";
import {
  changed,
  clipApp,
  commandsSent,
  face,
  grip,
  openClip,
  openEmpty,
  picker,
  slot,
  song,
  states,
} from "./clipHarness";

vi.mock(import("../api"));

const AT = { track: { id: 90 }, scene: { clip: 51 } };
const bar = () => within(screen.getByRole("contentinfo"));
const undo = () => screen.getByRole("button", { name: "Undo" });
const importInto = () => picker().getByRole("button", { name: "取り込む…" });
/** スロット 2 も、だれかが埋めた。 */
const filled = () => {
  const now = song();
  const [loops] = now.tracks;
  if (loops === undefined) throw new Error("no track");
  return { ...now, tracks: [{ ...loops, clips: [audioClip({ id: 51 }), audioClip({ id: 77 })] }] };
};
/** 画面に知らせが届く前に、CLI が、同じ中身の別の文書を開いた。 */
const openCopy = (notify = false) =>
  external({ document: NEXT_DOC, revision: 0 }, { op: "open", path: "/tmp/copy.aoto" }, notify);

beforeEach(() => {
  vi.mocked(api.pickAudioFile).mockReset().mockResolvedValue("/tmp/found.wav");
});

test("an import into a slot belongs to the document in which it was pressed", async () => {
  const user = await openEmpty();
  openCopy();
  await user.click(importInto());
  await settled();
  expect(api.pickAudioFile).not.toHaveBeenCalled();
  expect(requests()).toEqual([]);
  expect(bar().getByText(/別の文書に替わりました/u)).toBeDefined();
});

test("an import into a slot that was filled meanwhile asks for no file and says why", async () => {
  const user = await openEmpty();
  external({ revision: 1, project: filled() }, { op: "show" }, false);
  await user.click(importInto());
  await settled();
  expect(api.pickAudioFile).not.toHaveBeenCalled();
  expect(requests()).toEqual([]);
  // 読み直した画面には、埋めたクリップの欄が出ている。理由は、そこに出る。
  expect(within(screen.getByRole("region", { name: "Loops Break の音" })).getByRole("alert").textContent).toContain(
    "もう空ではない",
  );
});

test("a slot filled while the file is being chosen is refused by the app, not written over", async () => {
  const user = await openEmpty();
  answering(strictly());
  vi.mocked(api.pickAudioFile).mockImplementation(() => {
    external({ revision: 1, project: filled() }, { op: "show" }, false);
    return Promise.resolve("/tmp/found.wav");
  });
  await user.click(importInto());
  await settled();
  // 送ったものは、選ぶ前に読んだ revision を前提にしている。
  expect(requests()).toMatchObject([{ op: "asset_import", expected_revision: 0 }]);
  expect(slot(2).textContent).toContain("Break");
});

test("a sound chosen behind an undo that fills the slot again is not put over it", async () => {
  const user = await openEmpty();
  answering(clipApp(filled()));
  const deliver = hold();
  await user.click(undo());
  await user.click(picker().getByRole("button", { name: /pad\.wav/u }));
  await deliver();
  expect(commandsSent()).toEqual([{ type: "undo" }]);
});

test("a region edge moved behind an undo keeps what the undo brought back at the other edge", async () => {
  const before = { region: { start: 0, end: 48_000 } };
  const user = await openClip({ project: song({ region: { start: 0, end: 24_000 } }) });
  answering(clipApp(song(before)));
  const deliver = hold();
  await user.click(undo());
  const start = grip("区間の始点");
  down(start, 0);
  move(start, 60);
  up(start, 60);
  await deliver();
  expect(commandsSent()).toEqual([{ type: "undo" }, { type: "clip_set_region", ...AT, start: 9600, end: 48_000 }]);
});

test("a value waiting behind an undo that brings another clip back is not sent to it", async () => {
  const user = await openClip();
  answering(clipApp(song({}, audioClip({ id: 50 }))));
  const deliver = hold();
  await user.click(undo());
  const start = grip("鳴り始め");
  down(start, 0);
  move(start, 60);
  await deliver();
  move(start, 90);
  up(start, 90);
  await settled();
  expect(commandsSent()).toEqual([{ type: "undo" }]);
});

test.each([
  ["another id", { asset: 71 }],
  ["another file", { asset: 72 }],
] as const)("a place held in the old sound is let go when the clip plays %s", async (_what, change) => {
  await openClip();
  const start = grip("鳴り始め");
  down(start, 0);
  move(start, 60);
  await settled();
  changed(3, { project: song({ ...change, start: 9600 }) });
  move(start, 150);
  up(start, 150);
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_start", ...AT, frame: 9600 }]);
});

test("the loop is switched only for the sound that was seen", async () => {
  const user = await openClip();
  answering(clipApp(song({ asset: 71 })));
  const deliver = hold();
  await user.click(undo());
  await user.click(face().getByRole("button", { name: "ループ" }));
  await deliver();
  expect(sent()).toEqual({ type: "undo" });
  expect(requests()).toHaveLength(1);
});

test("the loop pressed twice while waiting goes on and off again", async () => {
  const user = await openClip();
  const deliver = hold();
  const button = face().getByRole("button", { name: "ループ" });
  await user.click(button);
  await user.click(button);
  await deliver();
  expect(commandsSent()).toMatchObject([{ enabled: true }, { enabled: false }]);
});

test("a loop handle that disappears while held ends its drag; the next drag writes only its own value", async () => {
  const looping = { looping: true, loop_span: { start: 24_000, end: 48_000 } };
  await openClip({ project: song(looping) });
  const held = grip("ループの始点");
  const released = vi.spyOn(held, "releasePointerCapture");
  down(held, 150);
  changed(1, { project: song({ ...looping, looping: false }) });
  expect(held.isConnected).toBe(false);
  expect(released).toHaveBeenCalledWith(5);
  move(held, 200);
  const start = grip("鳴り始め");
  down(start, 0);
  move(start, 60);
  up(start, 60);
  await settled();
  expect(commandsSent()).toEqual([{ type: "clip_set_start", ...AT, frame: 9600 }]);
});

test("a document opened during a drag ends it, even if it holds the same clip of the same sound", async () => {
  await openClip();
  const start = grip("鳴り始め");
  down(start, 0);
  move(start, 60);
  await settled();
  act(() => {
    openCopy(true);
  });
  move(start, 150);
  up(start, 150);
  await settled();
  expect(commandsSent()).toHaveLength(1);
});

test("a file mended or checked for one document says nothing about the same clip in the next one", async () => {
  const missing = { samples: states("missing") };
  const user = await openClip(missing);
  openCopy();
  await user.click(face().getByRole("button", { name: "探す…" }));
  await settled();
  expect(api.pickAudioFile).not.toHaveBeenCalled();
  expect(requests()).toEqual([]);
  expect(bar().getByText(/別の文書に替わりました/u)).toBeDefined();
});

test("the result of checking the files belongs to the document that was checked", async () => {
  const seen = { asset: BREAK.id, file: "a.wav", state: "ok", checked: "length" } as const;
  const user = await openClip({ samples: states("damaged"), asset_files: [seen] });
  answering((_request, { document, path, revision }) => {
    // 確かめているあいだに、同じ中身の別の文書に替わった。答えは、前の文書のもの。
    openCopy();
    const verified = [{ ...seen, state: "changed" as const, checked: "content" as const }];
    const nothing = { unused: [], restored: [], removed: [], left: [], quarantine: [] };
    return { result_of: { document, path, revision }, asset_report: { ...nothing, verified } };
  });
  await user.click(face().getByRole("button", { name: "確かめ直す" }));
  await settled();
  expect(requests()).toEqual([{ op: "asset_verify" }]);
  expect(screen.queryByRole("button", { name: /使えない音声ファイル/u })).toBeNull();
});
