// マス目の上を運ぶあいだ、描き直すのは、元と、離れたスロットと、入ったスロットだけ (クリップも、一覧からの音も)。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, renderApp, serve } from "./appHarness";
import { down } from "./chainHarness";
import { view } from "./fixtures";
import { SONG, soundRowOf } from "./foundCarry";
import { openHearing } from "./hearScene";
import { marks, openSession, over, slot } from "./moveHarness";
import { redrawn } from "./slotRenders";

vi.mock(import("../api"));
vi.mock(import("../logic/mapTargets"), { spy: true });

/** 何も変わっていないが、どれも新しい答えが届いた。 */
const answered = () => {
  act(() => {
    external({ revision: 1, project: structuredClone(SONG) }, { op: "show" });
  });
};

test("a clip that is carried draws its own slot and the ones it leaves and enters", async () => {
  await openSession();
  const grabbed = slot("Bass シーン1");
  expect(await redrawn(() => down(grabbed, 10, 10))).toEqual([]);
  const onto = (name: string, keys = {}) =>
    redrawn(() => {
      over(grabbed, slot(name), keys);
    });
  expect(await onto("Drums シーン1")).toEqual(["10/1", "11/1"]);
  expect(await onto("Drums シーン1"), "同じスロットの上").toEqual([]);
  // 元のスロットは、置けるかどうかをポインターの形で見せる。
  expect(await onto("Drums シーン2")).toEqual(["10/1", "11/1", "11/2"]);
  expect(await onto("Loops シーン2"), "置けないところから、置けないところへ").toEqual(["11/2", "90/2"]);
  expect(await onto("Bass シーン2")).toEqual(["10/1", "10/2", "90/2"]);
  expect(await onto("Bass シーン2", { altKey: true }), "写すことにした").toEqual(["10/1", "10/2"]);
  expect(await redrawn(() => fireEvent.keyDown(document.body, { key: "Escape" }))).toEqual(["10/1", "10/2"]);
});

test("a found sound that is carried draws the slots it leaves and enters", async () => {
  serve(view({ project: SONG }));
  await renderApp();
  await openHearing();
  const row = soundRowOf(/Snare/u);
  const onto = (under: Element) =>
    redrawn(() => {
      over(row, under);
    });
  expect(await redrawn(() => down(row, 10, 10))).toEqual([]);
  expect(await onto(slot("Voice シーン1"))).toEqual(["12/1"]);
  expect(await onto(slot("Voice シーン1"))).toEqual([]);
  expect(await onto(slot("Kit シーン1"))).toEqual(["10/1", "12/1"]);
  expect(await onto(slot("Bass シーン1"))).toEqual(["10/1", "11/1"]);
  expect(await onto(document.body)).toEqual(["11/1"]);
  expect(await onto(slot("Voice シーン1"))).toEqual(["12/1"]);
  expect(await redrawn(answered), "運んでいるあいだに届いた答え").toEqual([]);
  expect(marks("Voice シーン1")).toEqual(["landing"]);
  expect(await redrawn(() => fireEvent.keyDown(document.body, { key: "Escape" }))).toEqual(["12/1"]);
});
