import { expect, test } from "vitest";
import { giveUp, liveDrafts, settle, textOf, typeIn, unsent, type Drafts } from "./draft";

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
