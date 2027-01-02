// クリップを移す・写す・複製する計算: どこに置けるか、いつ終わるか、何を送るか。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { bus, clip, project, track, view } from "../test/fixtures";
import type { Clip, Project } from "../types";
import {
  carryOf,
  carryWords,
  DRAG_THRESHOLD,
  dragOver,
  dropClip,
  gripClip,
  landedAt,
  landingName,
  liveHold,
  markOf,
  pasteClip,
  pointerOf,
  stillLifted,
  dragOf,
  type ClipDrag,
  type Lifted,
  type Pointing,
} from "./clipMoves";
import { parseSlot, slotAttribute, type Slot } from "./slots";
import { summaryOf } from "../test/summary";

/** Bass (10): Riff (50) と空。Drums (11): 空と Beat (52)。Loops (90): Break (51) と空。リターン (20)。 */
const song = (bass: (Clip | null)[] = [clip({ name: "Riff" }), null]): Project =>
  project({
    tracks: [
      track({ clips: bass }),
      track({ id: 11, name: "Drums", clips: [null, clip({ id: 52, name: "Beat" })] }),
      loops([audioClip({ id: 51 }), null]),
      bus("return"),
    ],
    assets: [BREAK],
  });
const at = (trackId: number, scene: number): Slot => ({ track: trackId, scene });
const RIFF = at(10, 1);
const START = { x: 100, y: 100 };
const drag = (change: Partial<ClipDrag> = {}): ClipDrag => ({
  clip: 50,
  from: RIFF,
  way: "move",
  over: null,
  ...change,
});
const ELSEWHERE = { x: 0, y: 0 };
/** 動かしたあと、その点で見えるもの。 */
const seen = (over: Slot | null, copying = false, point = ELSEWHERE): Pointing => ({ point, over, copying });
const lifted = (change: Partial<Lifted> = {}): Lifted => ({ clip: 50, from: RIFF, way: "move", ...change });
/** 無いはずのないもの。 */
function sure<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("the fixture has it");
  return value;
}
const landing = (over: Slot, held: Partial<ClipDrag> = {}) =>
  carryOf(song(), drag({ over, ...held }), null, null)?.landing;

test("only a slot with a clip can be gripped, and a small shake is still a click", () => {
  expect(gripClip(null, RIFF, START)).toBeNull();
  const grip = sure(gripClip(summaryOf(clip()), RIFF, START));
  const to = (x: number, y: number) => dragOf(dragOver(grip, seen(RIFF, false, { x: START.x + x, y: START.y + y })));
  expect(to(DRAG_THRESHOLD - 1, 0)).toBeNull();
  expect(to(0, -DRAG_THRESHOLD)).toEqual(drag({ over: RIFF }));
  expect(to(-3, 4)).not.toBeNull();
  expect(dragOf(null)).toBeNull();
});

test("a drag is a new value only when the slot or the way changes", () => {
  const first = dragOver({ clip: 50, from: RIFF, start: START }, seen(at(10, 2)));
  expect(first).toEqual(drag({ over: at(10, 2) }));
  expect(dragOver(first, seen(at(10, 2)))).toBe(first);
  expect(dragOver(first, seen(at(10, 2), true))).toEqual({ ...first, way: "copy" });
  expect(dragOf(dragOver(first, seen(at(11, 2))))?.over).toEqual(at(11, 2));
  expect(dragOf(dragOver(first, seen(at(10, 1))))?.over).toEqual(at(10, 1));
  const outside = dragOver(first, seen(null));
  expect(dragOf(outside)?.over).toBeNull();
  expect(dragOver(outside, seen(null))).toBe(outside);
});

test("a drag lives only while its clip is in the slot it was taken from, and the slot under it exists", () => {
  const held = drag({ over: at(11, 1) });
  expect(liveHold(held, song())).toBe(held);
  expect(liveHold(null, song())).toBeNull();
  const grip = gripClip(summaryOf(clip()), RIFF, START);
  expect(liveHold(grip, song())).toBe(grip);
  expect(liveHold(grip, song([null, clip()]))).toBeNull();
  // 消えた、動いた、別のクリップに替わった。
  for (const clips of [
    [null, null],
    [null, clip()],
    [clip({ id: 99 }), null],
  ]) {
    expect(liveHold(held, song(clips))).toBeNull();
  }
  const without = (id: number) => project({ tracks: song().tracks.filter((one) => one.id !== id) });
  expect(liveHold(held, without(11))).toBeNull();
  // 番号がずれても、同じスロット。
  expect(liveHold(held, without(90))).toBe(held);
  expect(liveHold(drag({ over: at(11, 2) }), { ...song(), scenes: song().scenes.slice(0, 1) })).toBeNull();
});

test("a cut clip is held while it stays in its slot, a copied one while it exists", () => {
  const moved = song([null, clip()]);
  expect(stillLifted(lifted(), song())).not.toBeNull();
  expect(stillLifted(lifted(), moved)).toBeNull();
  expect(stillLifted(lifted({ way: "copy" }), moved)).not.toBeNull();
  expect(stillLifted(lifted({ way: "copy" }), song([null, null]))).toBeNull();
  expect(stillLifted(null, song())).toBeNull();
});

test("only an empty slot of a track of the right kind takes the clip, and the reason is said", () => {
  expect(landing(at(10, 2))?.refusal).toBeNull();
  expect(landing(at(11, 1))?.refusal).toBeNull();
  expect(landing(at(11, 2))?.refusal).toContain("もうクリップがあります");
  expect(landing(at(90, 2))?.refusal).toContain("ノートのクリップ");
  // 埋まっていても、種類が先。
  expect(landing(at(90, 1))?.refusal).toContain("ノートのクリップ");
  const loop = { clip: 51, from: at(90, 1) };
  expect(landing(at(90, 2), loop)?.refusal).toBeNull();
  expect(landing(at(10, 2), loop)?.refusal).toContain("オーディオクリップ");
  // もとのスロット、リターン、もう無いスロット。
  for (const none of [RIFF, at(20, 1), at(10, 9), at(99, 1)]) expect(landing(none)).toBeNull();
});

test("the slots, the pointer and the spoken words say the same", () => {
  const state = song();
  const [bass, drums] = [sure(state.tracks[0]), sure(state.tracks[1])];
  const [intro, drop] = [sure(state.scenes[0]), sure(state.scenes[1])];
  const ok = sure(carryOf(state, drag({ over: at(11, 1) }), null, null));
  expect([markOf(ok, bass, intro), markOf(ok, drums, intro), markOf(ok, drums, drop)]).toEqual([
    "lifted",
    "landing",
    null,
  ]);
  expect([pointerOf(ok), pointerOf({ ...ok, way: "copy" })]).toEqual(["carrying", "copying"]);
  expect([landingName(ok), landingName({ ...ok, way: "copy" })]).toEqual(["→ Riff", "＋ Riff"]);
  expect(carryWords(ok)).toBe("「Riff」を Drums シーン1 へ移す");
  const no = sure(carryOf(state, drag({ over: at(11, 2), way: "copy" }), null, null));
  expect([markOf(no, bass, intro), markOf(no, drums, drop), pointerOf(no)]).toEqual(["lifted", "refused", "nowhere"]);
  expect(carryWords(no)).toContain("Drums シーン2 には置けません");
  const out = sure(carryOf(state, drag(), null, null));
  expect(pointerOf(out)).toBe("nowhere");
  expect(carryWords(out)).toContain("Esc でやめる");
  expect([carryWords(null), markOf(null, bass, intro)]).toEqual(["", null]);
  // 持っているだけのとき: 行き先は、選んでいるスロット。コピーなら、元に印は付けない。
  const cut = carryOf(state, null, lifted(), at(11, 1));
  const copied = carryOf(state, null, lifted({ way: "copy" }), at(11, 1));
  expect([markOf(cut, bass, intro), markOf(copied, bass, intro)]).toEqual(["lifted", null]);
  expect([markOf(cut, drums, intro), markOf(copied, drums, intro)]).toEqual(["landing", "landing"]);
});

test("a drop sends one move or copy by id, and nothing where the clip cannot land", () => {
  const refs = { track: { id: 10 }, scene: { clip: 50 }, to_track: { id: 11 }, to_scene: { id: 1 } };
  expect(dropClip(song(), drag({ over: at(11, 1) }), seen(at(11, 1)))).toEqual({ type: "clip_move", ...refs });
  expect(dropClip(song(), drag({ over: at(11, 1), way: "copy" }), seen(at(11, 1), true))).toEqual({
    type: "clip_copy",
    ...refs,
  });
  for (const over of [null, RIFF, at(11, 2), at(90, 2)])
    expect(dropClip(song(), drag({ over }), seen(over))).toBeNull();
  // 見せていた行き先・置き方と、離したところが違う。
  for (const other of [seen(null), seen(at(10, 2)), seen(at(11, 1), true)])
    expect(dropClip(song(), drag({ over: at(11, 1) }), other)).toBeNull();
});

test("a paste sends also where the app will refuse, and follows a copied clip that moved", () => {
  expect(pasteClip(song(), lifted(), at(11, 2))).toMatchObject({ type: "clip_move", to_scene: { id: 2 } });
  expect(pasteClip(song(), lifted({ way: "copy" }), RIFF)).toMatchObject({ type: "clip_copy", to_track: { id: 10 } });
  const away = project({ tracks: [track({ clips: [null, null] }), track({ id: 11, clips: [clip(), null] })] });
  expect(pasteClip(away, lifted({ way: "copy" }), RIFF)).toMatchObject({ track: { id: 11 }, scene: { clip: 50 } });
  expect(pasteClip(song([null, null]), lifted(), at(11, 1))).toBeNull();
});

test("the selection follows a clip that landed, and stays for every other request", () => {
  const answer = view({ project: song([clip(), clip({ id: 70 })]) });
  const to = { to_track: { id: 11 }, to_scene: { id: 1 } };
  const from = { track: { id: 10 }, scene: { clip: 50 } };
  const landed = (command: Parameters<typeof landedAt>[0]) => landedAt(command, answer);
  expect(landed({ op: "dispatch", command: { type: "clip_move", ...from, ...to } })).toEqual(at(11, 1));
  expect(landed({ op: "dispatch", command: { type: "clip_copy", ...from, ...to } })).toEqual(at(11, 1));
  expect(landed({ op: "dispatch", command: { type: "clip_duplicate", ...from } })).toEqual(at(10, 2));
  // どの列でも: いちばん新しいクリップは、別のトラックにある。
  const wide = view({ project: song() });
  expect(landedAt({ op: "dispatch", command: { type: "clip_duplicate", ...from } }, wide)).toEqual(at(11, 2));
  expect(landed({ op: "dispatch", command: { type: "clip_clear", ...from } })).toBeNull();
  expect(landed({ op: "show" })).toBeNull();
});

test("the name of a slot on an element reads back, and nothing else does", () => {
  expect(parseSlot(slotAttribute(at(90, 2))["data-slot"])).toEqual(at(90, 2));
  // 大きな ID も、そのまま。
  for (const id of [1, 100, 101, 12_345]) expect(parseSlot(slotAttribute(at(id, id))["data-slot"])).toEqual(at(id, id));
  for (const name of [null, undefined, "", "90", "90/", "a/1", "1/2/3"]) expect(parseSlot(name)).toBeNull();
});

test("the slot a copied clip has left is a place to land, and the slot it is in now is not", () => {
  // CLI が、⌘C のあとで、シーン 1 からシーン 2 へ動かした。
  const moved = song([null, clip({ name: "Riff" })]);
  const copied = lifted({ way: "copy" });
  const left = carryOf(moved, null, copied, RIFF);
  expect(left?.landing).toMatchObject({ at: RIFF, refusal: null });
  expect(carryWords(left)).toContain("へ写す");
  expect(carryOf(moved, null, copied, at(10, 2))?.landing).toBeNull();
  expect(pasteClip(moved, copied, RIFF)).toMatchObject({ type: "clip_copy", to_scene: { id: 1 } });
});

/** どのトラックのスロットも、まだ分からない。 */
const unknown = (from: Project): Project => ({
  ...from,
  tracks: from.tracks.map((own) => Object.assign({ ...own }, { clips: { at: 9, list: null } })),
});

test("a clip that is carried or cut is not let go while the slots of its track are not known", () => {
  const held = drag({ over: at(11, 1) });
  expect(liveHold(held, unknown(song()))).toBe(held);
  for (const way of ["move", "copy"] as const) {
    const cut: Lifted = { way, clip: 50, from: RIFF };
    expect(stillLifted(cut, unknown(song()))).toBe(cut);
    expect(stillLifted(cut, song([null, null]))).toBeNull();
    // 置く先にも、まだならない: 何があるか分からない。
    expect(pasteClip(unknown(song()), cut, at(10, 2))).toBeNull();
  }
  expect(liveHold(held, unknown({ ...song(), tracks: song().tracks.slice(1) }))).toBeNull();
});
