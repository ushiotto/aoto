import { expect, test } from "vitest";
import {
  answered,
  cancelAll,
  giveUp,
  isTyping,
  leaveAll,
  liveDrafts,
  refusedAs,
  refusedIn,
  settle,
  textOf,
  typeIn,
  unsent,
  type Drafts,
} from "./draft";

type Side = "from" | "to";
const NONE: Drafts<Side> = new Map();
const shown = (from: number, to: number) => ({
  from: { text: String(from), on: `${from} 4/4` },
  to: { text: String(to), on: `${to} 4/4` },
});
const NOW = shown(0, 8);

test("a field shows what is typed in it, and the others what is there", () => {
  const drafts = typeIn(NONE, NOW, "from", "2");
  expect([textOf(drafts, NOW, "from"), textOf(drafts, NOW, "to")]).toEqual(["2", "8"]);
  expect(textOf(drafts, shown(0, 9), "to")).toBe("9");
});

test("only the fields that were typed in are sent, and only once", () => {
  expect(unsent(NONE, NOW)).toBeNull();
  expect(unsent(typeIn(NONE, NOW, "from", "0"), NOW)).toBeNull();
  const typed = typeIn(NONE, NOW, "from", "2");
  expect(unsent(typed, NOW)).toEqual({ from: "2" });
  const sent = settle(typed);
  expect(unsent(sent, NOW)).toBeNull();
  // まだ通っていないものは、次に送るときも一緒に。打ち直してもとの文字にしたら、それを送る。
  expect(unsent(typeIn(sent, NOW, "to", "9"), NOW)).toEqual({ from: "2", to: "9" });
  expect(unsent(typeIn(sent, NOW, "from", "0"), NOW)).toEqual({ from: "0" });
});

test("a field that changed underneath gives up its draft, and only that one", () => {
  const drafts = typeIn(typeIn(NONE, NOW, "from", "2"), NOW, "to", "9");
  expect(liveDrafts(drafts, NOW)).toBe(drafts);
  expect(Array.from(liveDrafts(drafts, shown(1, 8)).keys())).toEqual(["to"]);
  // 文字が同じでも、読み方が替われば別のもの。
  const waltz = { from: { ...NOW.from, on: "0 3/4" }, to: NOW.to };
  expect(Array.from(liveDrafts(drafts, waltz).keys())).toEqual(["to"]);
});

test("what cannot be read goes back to what was sent last, or to what is there", () => {
  const drafts = typeIn(typeIn(settle(typeIn(NONE, NOW, "from", "2")), NOW, "from", "x"), NOW, "to", "y");
  const back = giveUp(drafts);
  expect([textOf(back, NOW, "from"), textOf(back, NOW, "to")]).toEqual(["2", "8"]);
});

test("an answer ends the draft it is for, and leaves what was typed after it", () => {
  const sent = settle(typeIn(NONE, NOW, "from", "2"));
  expect(answered(sent, { from: "2" })).toEqual(NONE);
  // あとの答えを待っているものは、前の答えでは終わらない。
  expect(answered(sent, { from: "1" })).toEqual(sent);
  const more = answered(typeIn(sent, NOW, "from", "23"), { from: "2" });
  expect(textOf(more, NOW, "from")).toBe("23");
  // 打ち直してもとの文字にしたら、もう、送るものは無い。
  expect(unsent(typeIn(more, NOW, "from", "0"), NOW)).toBeNull();
  const other = typeIn(sent, NOW, "to", "9");
  expect(Array.from(answered(other, { from: "2" }).keys())).toEqual(["to"]);
});

test("a refused text is marked, goes out again on demand or with the other side, and is dropped on leaving", () => {
  const sent = settle(typeIn(NONE, NOW, "from", "9"));
  expect(refusedIn(sent, "from")).toBe(false);
  expect(refusedAs(sent, { from: "1" })).toEqual(sent);
  const refused = refusedAs(sent, { from: "9" });
  expect([refusedIn(refused, "from"), refusedIn(refused, "to")]).toEqual([true, false]);
  expect([unsent(refused, NOW), unsent(refused, NOW, true), unsent(sent, NOW, true)]).toEqual([
    null,
    { from: "9" },
    null,
  ]);
  expect(unsent(typeIn(refused, NOW, "to", "12"), NOW)).toEqual({ from: "9", to: "12" });
  expect(refusedIn(settle(refused), "from")).toBe(false);
  // 打ち直しているあいだは、しるしは付かない。読めなければ、断られたものに戻る。
  const retyped = typeIn(refused, NOW, "from", "x");
  expect([refusedIn(retyped, "from"), refusedIn(giveUp(retyped), "from")]).toEqual([false, true]);
  expect([leaveAll(refused), leaveAll(sent), leaveAll(retyped)]).toEqual([NONE, sent, retyped]);
});

test("giving up throws away what is typed or refused, but not what waits for its answer", () => {
  const sent = settle(typeIn(NONE, NOW, "from", "2"));
  const both = typeIn(sent, NOW, "to", "9");
  expect([isTyping(NONE), isTyping(sent), isTyping(both)]).toEqual([false, false, true]);
  expect(cancelAll(both)).toEqual(sent);
  const refused = refusedAs(sent, { from: "2" });
  expect([isTyping(refused), cancelAll(refused)]).toEqual([true, NONE]);
});
