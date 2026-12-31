// クリップをキーで運ぶ: ⌘X / ⌘C で持ち、矢印で選び、⌘V で置く。⌘D で下へ複製する。
import { act, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { live, NEXT_DOC } from "./appHarness";
import { clip } from "./fixtures";
import { changed, commandsSent, marks, openSession, said, slot, song } from "./moveHarness";

vi.mock(import("../api"));

const FROM = { track: { id: 10 }, scene: { clip: 50 } };
const TO_DRUMS = { to_track: { id: 11 }, to_scene: { id: 1 } };
const BELOW = { to_track: { id: 10 }, to_scene: { id: 2 } };

/** セッションを開き、マス目にフォーカスを置いたところ。 */
async function openGrid() {
  const user = await openSession();
  act(() => {
    screen.getByRole("main").focus();
  });
  return user;
}

test("the keyboard moves a clip: cut, go to the slot, paste; the focus stays in the grid", async () => {
  const user = await openGrid();
  await user.keyboard("{ArrowRight}{Meta>}x{/Meta}");
  expect(marks("Bass シーン1")).toEqual(["lifted"]);
  expect(said()).toContain("Esc でやめる");
  await user.keyboard("{ArrowDown}");
  expect(marks("Bass シーン2")).toEqual(["landing"]);
  expect(said()).toBe("「Riff」を Bass シーン2 へ移す");
  // 持つだけでは、何も送らない。
  expect(await commandsSent()).toEqual([]);
  await user.keyboard("{Meta>}v{/Meta}");
  expect(await commandsSent()).toEqual([{ type: "clip_move", ...FROM, ...BELOW }]);
  expect(screen.getByText(live("clip-move id:10 clip:50 id:10 id:2"))).toBeDefined();
  expect(slot("Bass シーン2").classList.contains("selected")).toBe(true);
  expect(document.activeElement).toBe(screen.getByRole("main"));
  // 貼ったら、もう持っていない。
  expect(said()).toBe("");
  await user.keyboard("{ArrowUp}{Meta>}v{/Meta}");
  expect(await commandsSent()).toHaveLength(1);
});

test("a copied clip can be pasted again, and a refused paste keeps the selection and says why", async () => {
  const user = await openGrid();
  await user.keyboard("{ArrowRight}{Meta>}c{/Meta}{ArrowRight}");
  expect(marks("Bass シーン1")).toEqual([]);
  await user.keyboard("{Meta>}v{/Meta}");
  expect(await commandsSent()).toEqual([{ type: "clip_copy", ...FROM, ...TO_DRUMS }]);
  await user.keyboard("{ArrowDown}");
  expect(marks("Drums シーン2")).toEqual(["refused"]);
  await user.keyboard("{Meta>}v{/Meta}");
  expect(await screen.findByTitle(/already has a clip/u)).toBeDefined();
  expect(slot("Drums シーン2").classList.contains("selected")).toBe(true);
  await user.keyboard("{ArrowLeft}{Meta>}v{/Meta}");
  expect((await commandsSent()).at(-1)).toEqual({ type: "clip_copy", ...FROM, ...BELOW });
});

test("Escape, a clip that is gone and another document let go of what was cut", async () => {
  const user = await openGrid();
  await user.keyboard("{ArrowRight}{Meta>}x{/Meta}{Escape}");
  expect(said()).toBe("");
  await user.keyboard("{Meta>}x{/Meta}");
  changed(1, { project: song([null, null]) });
  changed(2, { project: song() });
  expect(said()).toBe("");
  await user.keyboard("{Meta>}c{/Meta}");
  expect(said()).not.toBe("");
  changed(0, { document: NEXT_DOC });
  expect(said()).toBe("");
  expect(await commandsSent()).toEqual([]);
});

test("Command-D duplicates into the first empty slot below and selects it", async () => {
  const user = await openGrid();
  await user.keyboard("{ArrowRight}{Meta>}d{/Meta}");
  expect(await commandsSent()).toEqual([{ type: "clip_duplicate", ...FROM }]);
  expect(screen.getByText(live("clip-duplicate id:10 clip:50"))).toBeDefined();
  expect(slot("Bass シーン2").classList.contains("selected")).toBe(true);
});

test("undoing a move takes the selection back with the clip", async () => {
  const user = await openGrid();
  await user.keyboard("{ArrowRight}{Meta>}x{/Meta}{ArrowDown}{Meta>}v{/Meta}");
  expect(await screen.findByRole("button", { name: /^Bass シーン2 Riff/u })).toBeDefined();
  expect(slot("Bass シーン2").classList.contains("selected")).toBe(true);
  await user.keyboard("{Meta>}z{/Meta}");
  expect(await screen.findByRole("button", { name: /^Bass シーン1 Riff/u })).toBeDefined();
  expect(slot("Bass シーン1").classList.contains("selected")).toBe(true);
});

test("a name that is being typed keeps the keys to itself: nothing is cut, copied, pasted or duplicated", async () => {
  const user = await openGrid();
  await user.keyboard("{ArrowRight}");
  await user.dblClick(screen.getByText("Bass"));
  expect(document.activeElement?.tagName).toBe("INPUT");
  await user.keyboard("{Meta>}x{/Meta}{Meta>}c{/Meta}{Meta>}v{/Meta}{Meta>}d{/Meta}");
  expect(await commandsSent()).toEqual([]);
  expect(said()).toBe("");
});

test("Command-D in another track selects the copy there", async () => {
  const drums = [clip({ id: 52, name: "Beat" }), null];
  const user = await openSession(song(undefined, drums));
  act(() => {
    screen.getByRole("main").focus();
  });
  await user.keyboard("{ArrowRight}{ArrowRight}{Meta>}d{/Meta}");
  expect((await commandsSent()).map(({ type }) => type)).toEqual(["clip_duplicate"]);
  expect(slot("Drums シーン2").classList.contains("selected")).toBe(true);
});
