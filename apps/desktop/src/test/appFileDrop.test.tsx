// Finder から窓に落とす音声ファイル。落とす前に行き先が見え、送るのは依頼 1 つだけ。断るときは、下の帯がわけを言う。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, external, renderApp, requests, seen, serve } from "./appHarness";
import { carryFiles, carryTo, settled, tellDrag } from "./fileCarry";
import { clip, project, view } from "./fixtures";
import { SONG, songWith } from "./foundCarry";
import { marks, point, slot } from "./moveHarness";
import { drumTrack, padOn } from "./padFixture";
import { press } from "./screenSteps";

vi.mock(import("../api"));

const PATH = "/tmp/Snare.wav";
const note = () => document.querySelector(".drop-note")?.textContent ?? null;
const said = () => document.querySelector(".status")?.textContent;
const sent = async (drop: () => void) => {
  drop();
  await settled();
  return requests().filter(({ op }) => op === "asset_import");
};

beforeEach(async () => {
  serve(view({ project: SONG }));
  await renderApp();
});

test("a file shows where it goes, and goes there as one request", async () => {
  const drop = carryTo("Voice シーン1");
  expect(marks("Voice シーン1")).toEqual(["landing"]);
  expect(note()).toBe("「Snare.wav」を Voice › シーン 1 に取り込む");
  expect(requests()).toEqual([]);
  const into = { type: "slot", track: { id: 12 }, scene: { id: 1 } };
  expect(await sent(drop)).toEqual([{ op: "asset_import", path: PATH, into, ...seen(0) }]);
  expect(note()).toBeNull();
  expect(marks("Voice シーン1")).toEqual([]);
});

test("anywhere else the file is only taken into the project", async () => {
  const drop = carryFiles([PATH], null);
  expect(note()).toContain("どこにも置かない");
  expect(await sent(drop)).toEqual([{ op: "asset_import", path: PATH, ...seen(0) }]);
});

test("a pad in the panel of the track is marked and takes the file", async () => {
  external({ project: project({ tracks: [drumTrack([padOn(20, 38, null, { name: "Snare" })])] }) }, { op: "show" });
  await press("Drums のデバイスチェーン");
  const pad = screen.getByRole("option", { name: /^D1 Snare/u });
  const drop = carryFiles([PATH], pad);
  expect(pad.className).toContain("landing");
  expect(await sent(drop)).toMatchObject([{ into: { type: "pad", track: { id: 10 }, pad: { id: 20 } } }]);
});

test("several files, or a place that takes none, send nothing and say why", async () => {
  expect(await sent(carryTo("Voice シーン1", [PATH, "/tmp/b.wav"]))).toEqual([]);
  expect(said()).toContain("1 度に取り込めるのは、ファイル 1 つです");
  const drop = carryTo("Bass シーン1");
  expect(marks("Bass シーン1")).toEqual(["refused"]);
  expect(await sent(drop)).toEqual([]);
  expect(said()).toContain("ここには置けません");
});

test("while a dialog is open nothing is shown or taken, and the bar says why", async () => {
  fireEvent.keyDown(document.body, { key: "/", metaKey: true });
  expect(screen.getByRole("alertdialog")).toBeDefined();
  const drop = carryTo("Voice シーン1");
  expect(note()).toBeNull();
  expect(await sent(drop)).toEqual([]);
  expect(said()).toContain("ダイアログが出ているあいだは");
});

test("a file that leaves the window takes its mark along", () => {
  carryTo("Voice シーン1");
  tellDrag({ type: "leave" });
  expect([note(), marks("Voice シーン1")]).toEqual([null, []]);
});

test("a drop on a place that was not shown sends nothing", async () => {
  const drop = carryTo("Voice シーン1");
  point(slot("Kit シーン1"));
  expect(await sent(drop)).toEqual([]);
  expect(said()).toContain("行き先が変わりました");
});

test("a slot that is filled meanwhile no longer takes the file", async () => {
  const drop = carryTo("Voice シーン1");
  external({ project: songWith([clip({ id: 50, name: "New" }), null]), revision: 1 }, { op: "show" });
  await settled();
  expect(await sent(drop)).toEqual([]);
});

test("what the app says about a file it cannot read is in the bar", async () => {
  answering({ kind: "rejected", message: "this is not a WAV file" });
  await sent(carryFiles(["/tmp/notes.txt"], null));
  expect(said()).toContain("this is not a WAV file");
});

test("the window listens once, however often the screen is drawn", () => {
  expect(vi.mocked(api.onFileDrag)).toHaveBeenCalledTimes(1);
});
