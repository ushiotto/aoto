import { expect, test } from "vitest";
import type { SoundEntry } from "../types";
import { choiceIn, chosenAt, lostText, moved, pageOf, scrollFor, type Choice } from "./soundChoice";
import { UNFILTERED } from "./soundFilter";
import type { SoundList } from "./soundPages";
import { ROW_HEIGHT } from "./sounds";

const entry = (name: string, seen = name): SoundEntry => ({ path: `/s/${name}`, folder: "/s", seen, bytes: 1 });
const listOf = (sounds: SoundEntry[], change: Partial<SoundList> = {}): SoundList => ({
  report: { folders: [{ path: "/s", state: "scanned" }], index: { state: "ready", sounds: sounds.length } },
  words: "k",
  filter: UNFILTERED,
  sounds,
  matched: sounds.length,
  state: "settled",
  ...change,
});
const why = (choice: Choice | null) => [choice].map((one) => one && lostText(one)).join("");
const ABC = listOf([entry("a"), entry("b"), entry("c")]);

test("the choice follows its file when the list is made anew", () => {
  const chosen = chosenAt(ABC, 1);
  expect(choiceIn(ABC, chosen)).toMatchObject({ at: 1, state: "here" });
  const longer = listOf([entry("0"), entry("a"), entry("b"), entry("c")]);
  expect(choiceIn(longer, chosen)).toMatchObject({ at: 2, state: "here", sound: { path: "/s/b" } });
});

test("another content at the same place, or no file any more, ends the choice and says so", () => {
  const chosen = chosenAt(ABC, 1);
  const changed = choiceIn(listOf([entry("a"), entry("b", "new"), entry("c")]), chosen);
  expect(changed?.state).toBe("changed");
  expect(why(changed)).toContain("変わって");
  const gone = choiceIn(listOf([entry("a"), entry("c")]), chosen);
  expect(gone?.state).toBe("gone");
  expect(why(gone)).toContain("見つかりません");
  // 終わりの 1 つがなくなっても、読み終えていれば分かる。
  expect(choiceIn(listOf([entry("a"), entry("b")]), chosenAt(ABC, 2))?.state).toBe("gone");
});

test("until the list is read again as far as the choice, nothing is said to be gone", () => {
  const chosen = chosenAt(ABC, 2);
  const waiting = choiceIn(listOf([entry("a")], { matched: 3 }), chosen);
  expect(waiting).toMatchObject({ at: 2, state: "unread", sound: { path: "/s/c" } });
  expect(why(waiting)).toBe("");
  const failed = choiceIn(listOf([], { state: { why: "no" } }), chosen);
  expect(failed?.state, "待っても読めない").toBe("unlisted");
  expect(why(failed)).toContain("もう 1 度探して");
  // 続きだけを読めなかったなら、読めたところまでは、いまのもの。
  expect(choiceIn({ ...ABC, state: { why: "no" } }, chosen)?.state).toBe("here");
});

test("a file that moved behind what is read is not found, and comes back when it is read", () => {
  const chosen = chosenAt(ABC, 2);
  const first = [entry("0"), entry("a"), entry("b")];
  expect(choiceIn(listOf(first, { matched: 4 }), chosen)).toMatchObject({ at: 2, state: "gone" });
  expect(choiceIn(listOf([...first, entry("c")]), chosen)).toMatchObject({ at: 3, state: "here" });
});

test("without a choice there is nothing to look up", () => {
  expect(choiceIn(ABC, null)).toBeNull();
});

test("only what is read and listed can be chosen", () => {
  expect(chosenAt(ABC, 3)).toBeNull();
  expect(chosenAt({ ...ABC, report: null }, 0)).toBeNull();
});

test("moving begins at the first row and stops at both ends of what is read", () => {
  const at = (index: number) => choiceIn(ABC, chosenAt(ABC, index));
  expect(moved(ABC, null, 1)).toBe(0);
  expect(moved(ABC, at(0), 1)).toBe(1);
  expect(moved(ABC, at(0), -1)).toBe(0);
  expect(moved(ABC, at(1), 10)).toBe(2);
});

test("a page leaves one row of the page before, and is never nothing", () => {
  expect(pageOf(ROW_HEIGHT * 5 + 10)).toBe(4);
  expect(pageOf(0)).toBe(1);
});

test("the list moves only as far as the row needs", () => {
  const room = ROW_HEIGHT * 3;
  expect(scrollFor(1, 0, room)).toBe(0);
  expect(scrollFor(3, 0, room)).toBe(ROW_HEIGHT);
  expect(scrollFor(2, ROW_HEIGHT * 5, room)).toBe(ROW_HEIGHT * 2);
});
