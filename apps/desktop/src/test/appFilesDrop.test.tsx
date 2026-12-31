// Finder から窓に、いくつも一度に落とす音声ファイル。どこへ入るかが落とす前に全部見え、送るのは依頼 1 つだけ。
import { screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answering, external, renderApp, requests, seen, serve } from "./appHarness";
import { carryFiles, carryTo, settled } from "./fileCarry";
import { clipsIn, project, scenesOf, track, view } from "./fixtures";
import { marks, slot } from "./moveHarness";
import { drumTrack, padOn } from "./padFixture";
import { press } from "./screenSteps";

vi.mock(import("../api"));

const FILES = ["/tmp/Snare 10.wav", "/tmp/Snare 9.wav"];
const SORTED = ["/tmp/Snare 9.wav", "/tmp/Snare 10.wav"];
const scenes = scenesOf(3);
const voice = (...filled: number[]) => track({ id: 12, name: "Voice", role: "audio", clips: clipsIn(scenes, filled) });
const SONG = project({ scenes, tracks: [voice(2)] });
const note = () => document.querySelector(".drop-note")?.textContent ?? null;
const said = () => document.querySelector(".status")?.textContent;
const sent = async (drop: () => void) => {
  drop();
  await settled();
  return requests().filter(({ op }) => op === "assets_import" || op === "asset_import");
};
const rows = [1, 2, 3].map((number) => `Voice シーン${String(number)}`);

beforeEach(async () => {
  serve(view({ project: SONG }));
  await renderApp();
});

test("every slot that will be filled is marked with the name of its file, and one request is sent", async () => {
  const drop = carryTo("Voice シーン1", FILES);
  expect(rows.map((row) => marks(row))).toEqual([["landing"], [], ["landing"]]);
  expect([1, 3].map((number) => slot(`Voice シーン${String(number)}`).textContent)).toEqual([
    expect.stringContaining("＋ Snare 9.wav"),
    expect.stringContaining("＋ Snare 10.wav"),
  ]);
  expect(note()).toBe("2 個を Voice › シーン 1 から下へ取り込む (埋まっているところは飛ばす)");
  const into = { type: "slots", track: { id: 12 }, scene: { id: 1 } };
  expect(await sent(drop)).toEqual([{ op: "assets_import", order: { files: SORTED, into }, ...seen(0) }]);
  expect([note(), slot("Voice シーン1").className.includes("selected")]).toEqual([null, true]);
});

test("too few empty slots mark only the place under the files, and nothing is sent", async () => {
  const drop = carryTo("Voice シーン3", FILES);
  expect(rows.map((row) => marks(row))).toEqual([[], [], ["refused"]]);
  expect(await sent(drop)).toEqual([]);
  expect(said()).toContain("シーンをあと 1 個足すと、入ります");
});

test("anywhere else they are only taken into the project, as one request", async () => {
  expect(await sent(carryFiles(FILES, null))).toEqual([{ op: "assets_import", order: { files: SORTED }, ...seen(0) }]);
});

test("on the pads every note that will be filled is marked", async () => {
  external({ project: project({ tracks: [drumTrack([padOn(20, 38, null, { name: "Snare" })])] }) }, { op: "show" });
  await press("Drums のデバイスチェーン");
  const pad = screen.getByRole("option", { name: /^D1 Snare/u });
  const drop = carryFiles(FILES, pad);
  const marked = Array.from(document.querySelectorAll<HTMLElement>(".pad-cell.landing")).map(
    (cell) => cell.dataset["pad"],
  );
  // マス目は、上の段ほど高いノート。
  expect(new Set(marked)).toEqual(new Set(["10/39", "10/40"]));
  const into = { type: "pads", track: { id: 10 }, note: 38 };
  expect(await sent(drop)).toMatchObject([{ op: "assets_import", order: { into } }]);
});

test("the marks move on when a slot is taken while the files hang there", async () => {
  carryTo("Voice シーン1", FILES);
  external({ project: project({ scenes, tracks: [voice(1)] }), revision: 1 }, { op: "show" });
  await settled();
  expect(rows.map((row) => marks(row))).toEqual([[], ["landing"], ["landing"]]);
});

test("files the app cannot take select nothing, and the bar says why", async () => {
  const drop = carryTo("Voice シーン1", FILES);
  const app = { name: "several_refused", of: { of: 2, refused: 1, first: null } } as const;
  answering({ kind: "rejected", message: "1 of 2 files cannot be imported", app });
  await sent(drop);
  expect(said()).toContain("2 個のうち 1 個を取り込めないので、どれも取り込んでいません");
  expect(slot("Voice シーン1").className).not.toContain("selected");
});
