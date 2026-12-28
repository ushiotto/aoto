// 見つけた音を、一覧からスロットへ運ぶ。離す前に行き先が見え、送るのは、ボタンと同じ依頼 1 つだけ。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Clip } from "../types";
import { external, renderApp, requests, serve } from "./appHarness";
import { down, settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { carrySound, soundRowOf } from "./foundCarry";
import { choose, heard, list, openHearing, pathOf } from "./hearScene";
import { changed, marks, over, point, release, said, slot } from "./moveHarness";
import { samplerDevice } from "./samplerFixture";

vi.mock(import("../api"));

const songWith = (voice: (Clip | null)[]) =>
  project({
    tracks: [
      track({ id: 10, name: "Kit", devices: [samplerDevice(null)], clips: [clip({ id: 40, name: "Beat" }), null] }),
      track({ id: 11, name: "Bass", clips: [null, null] }),
      track({ id: 12, name: "Voice", role: "audio", devices: [], clips: voice }),
    ],
  });
const SONG = songWith([null, clip({ id: 41, name: "Take" })]);
beforeEach(async () => {
  serve(view({ project: SONG }));
  await renderApp();
  await openHearing({ on_choosing: true });
});

const imports = () => requests().flatMap((request) => (request.op === "asset_import" ? [request.into] : []));
const chosen = () => list().querySelector("[aria-selected=true]")?.getAttribute("title")?.split("\n")[0];
const drop = async (name: string) => {
  carrySound(/Snare/u, name)();
  await settled();
};

test("a sound that is carried onto an empty slot shows where it goes, and goes there as one request", async () => {
  const letGo = carrySound(/Snare/u, "Voice シーン1");
  expect(marks("Voice シーン1")).toEqual(["landing"]);
  expect(slot("Voice シーン1").textContent).toContain("＋ Snare.wav");
  expect(said()).toBe("「Snare.wav」を Voice › シーン 1 に取り込む");
  expect(soundRowOf(/Snare/u).classList.contains("carrying")).toBe(true);
  expect(requests(), "運んでいるあいだは、何も送らない").toEqual([]);
  letGo();
  await settled();
  expect(requests()).toMatchObject([
    {
      op: "asset_import",
      path: pathOf("Snare"),
      seen: "seen Snare.wav",
      into: { type: "slot", track: { id: 12 }, scene: { id: 1 } },
    },
  ]);
  expect(chosen()).toBe(pathOf("Snare"));
  expect(document.activeElement).toBe(list());
  expect(heard(), "運んでも、鳴らさない").toEqual([]);
});

test("a sampler takes the sound on any of its slots, and says so", async () => {
  const letGo = carrySound(/Snare/u, "Kit シーン1");
  expect(marks("Kit シーン1")).toEqual(["landing"]);
  expect(slot("Kit シーン1").textContent).toContain("サンプラー ← Snare.wav");
  letGo();
  await settled();
  expect(imports()).toEqual([{ type: "sampler", track: { id: 10 } }]);
});

test("a slot that cannot take a sound is shown as such, and nothing is sent", async () => {
  const letGo = carrySound(/Snare/u, "Bass シーン1");
  expect(marks("Bass シーン1")).toEqual(["refused"]);
  expect(said()).toContain("ここには置けません");
  letGo();
  await drop("Voice シーン2");
  carrySound(/Snare/u, null)();
  await settled();
  expect(requests()).toEqual([]);
  expect(marks("Bass シーン1")).toEqual([]);
});

test("Escape, and a release where nothing was shown, send nothing and choose nothing", async () => {
  const letGo = carrySound(/Snare/u, "Voice シーン1");
  fireEvent.keyDown(document.body, { key: "Escape" });
  expect(marks("Voice シーン1")).toEqual([]);
  expect(screen.getByRole("region", { name: "音を探す" }), "欄は閉じない").toBeTruthy();
  letGo();
  await settled();
  const elsewhere = carrySound(/Snare/u, "Bass シーン1");
  point(slot("Voice シーン1"));
  elsewhere();
  await settled();
  expect(requests()).toEqual([]);
  expect(chosen()).toBeUndefined();
});

test("a hand that shakes a little still chooses the sound", async () => {
  const row = soundRowOf(/Snare/u);
  down(row, 58, 58);
  over(row, slot("Voice シーン1"));
  expect(marks("Voice シーン1")).toEqual([]);
  release(row);
  await settled();
  expect(chosen()).toBe(pathOf("Snare"));
  expect(heard()).toEqual(["Snare"]);
  // 選んだあとも、もう 1 度押せる。
  await choose(/Kick/u);
  expect(chosen()).toBe(pathOf("Kick"));
});

test("a change from outside while a sound is carried is seen before the release", async () => {
  const letGo = carrySound(/Snare/u, "Voice シーン1");
  changed(1, { project: songWith([clip({ id: 60, name: "New" }), null]) });
  expect(marks("Voice シーン1")).toEqual(["refused"]);
  letGo();
  await settled();
  expect(requests()).toEqual([]);
});

test("another document ends the drag", async () => {
  const letGo = carrySound(/Snare/u, "Voice シーン1");
  external({ document: "00000000000000b2.0" }, { op: "show" });
  await settled();
  expect(marks("Voice シーン1")).toEqual([]);
  letGo();
  await settled();
  expect(requests()).toEqual([]);
});
