import { expect, test, vi } from "vitest";
import { project, view } from "../test/fixtures";
import { drumTrack, padOn } from "../test/padFixture";
import { commandsOf, endsOf, refusedBy } from "./action";
import { kitShown, unreadKit } from "./kitShown";

const KIT = drumTrack([padOn(1, 36, null)]);
const SEEN = view({ project: project({ tracks: [KIT] }) });
const UNREAD = { ...KIT, pads: { at: 9, list: null } };
const LATER = view({ project: project({ tracks: [UNREAD] }) });

test("the kit that was drawn stays while the pads are not known, in the same document and track only", () => {
  const before = { view: SEEN, track: KIT, busy: false };
  expect(kitShown(SEEN, KIT, null)).toEqual(before);
  expect(kitShown(LATER, UNREAD, before)).toEqual({ ...before, busy: true });
  expect(kitShown(LATER, UNREAD, null)).toBeNull();
  expect(kitShown({ ...LATER, document: "b.1" }, UNREAD, before)).toBeNull();
  expect(kitShown(LATER, { ...UNREAD, id: 11 }, before)).toBeNull();
  // 分かれば、前のものは使わない。パッドが 1 枚も無いことも、分かっている。
  const bare = drumTrack([]);
  expect(kitShown(LATER, bare, { ...before, busy: true })).toEqual({ view: LATER, track: bare, busy: false });
});

test("what is done to a kit that is not known sends nothing and says why", () => {
  const refused = vi.fn<() => void>();
  const own = unreadKit({ alone: { type: "pads_clear", track: { id: KIT.id } }, refused });
  expect(commandsOf(own, SEEN.project)).toEqual([]);
  expect(refusedBy(own, SEEN.project)?.refused).toContain("まだ読んでいます");
  // 打った欄は、行く末を待っている。
  expect(endsOf(own).refused).toBe(refused);
});
