import { expect, test } from "vitest";
import type { AssetState, AssetStatus, FilesSeen, SoundsSeen, View } from "../types";
import { asset } from "../test/samplerFixture";
import { project, view } from "../test/fixtures";
import { assetMark, assetRows } from "./assets";
import { drawnDisk, keepingSeen, withSeen } from "./onDisk";
import { INITIAL_SESSION, sessionReducer, type SessionEvent } from "./session";

const DOC = "1.1";
const file = (id: number, state: AssetStatus): AssetState => ({
  asset: id,
  file: `${id}.wav`,
  state,
  checked: "length",
});
const seen = (look: number, ...files: AssetState[]): FilesSeen => ({ look, files, folder: "/sounds" });
const told = (look: number, ...files: AssetState[]): SoundsSeen => ({ document: DOC, seen: seen(look, ...files) });
const song = project({ assets: [asset(40, "a.wav"), asset(41, "b.wav")] });
const shown = (sequence: number, disk: Partial<View>): View =>
  view({ document: DOC, sequence: String(sequence), project: song, ...disk });
const looking = (after: number) => drawnDisk({ looking: { after } });
const LOOKING = looking(3);
const OLD = drawnDisk({ seen: seen(3, file(40, "ok"), file(41, "missing")) });

test("まだ見ていない音声ファイルを、あるとも、無いとも言わない", () => {
  const first = shown(1, LOOKING);
  expect(assetRows(first, null).map(({ state, broken }) => [state, broken])).toEqual([
    ["調べています", false],
    ["調べています", false],
  ]);
  expect(assetMark(first, null)).toContain("ドライブ");
});

test("見ている途中の答えは、出していた状態を消さず、見えたら替わる", () => {
  const next = keepingSeen(shown(2, LOOKING), shown(1, OLD));
  expect(next).toMatchObject({ ...OLD, looking: 3 });
  expect(assetMark(next, null)).toBe("使えない音声ファイル 1 件・音声ファイルのドライブの答えを待っています");
  const after = withSeen(next, told(4, file(40, "ok"), file(41, "ok")));
  expect(after.looking).toBeUndefined();
  expect(assetMark(after, null)).toBeNull();
});

test("同じ状態への 2 つの答えが入れ替わって届いても、前に見たものに戻らない", () => {
  const ran = (disk: Partial<View>): SessionEvent => ({ kind: "ran", view: shown(1, disk), line: null, dropped: 0 });
  const newer = drawnDisk({ seen: seen(4, file(40, "missing"), file(41, "ok")) });
  const end = [ran(newer), ran(OLD)].reduce((state, event) => sessionReducer(state, event), INITIAL_SESSION);
  expect(end.view).toMatchObject(newer);
});

test("別の文書と、別の場所へ保存したあとのものには、前の状態を引きつがない", () => {
  const before = shown(1, { ...OLD, path: "/a.aoto" });
  expect(keepingSeen(shown(2, { ...LOOKING, path: "/b.aoto" }), before).asset_files).toBeUndefined();
  expect(keepingSeen(shown(2, { ...LOOKING, path: "/a.aoto", document: "1.2" }), before).asset_files).toBeUndefined();
  expect(withSeen(shown(2, { ...LOOKING, path: "/b.aoto" }), told(3, file(40, "ok"))).asset_files).toBeUndefined();
  expect(withSeen(before, { ...told(9), document: "1.2" })).toBe(before);
});

/** 決まった種から、いつも同じ数を作る。 */
function dice(seed: number) {
  let now = seed;
  return (below: number) => {
    now = (Math.imul(now, 1_103_515_245) + 12_345) & 0x7f_ff_ff_ff;
    return (now >> 8) % below;
  };
}

const stateOf = (look: number) => [file(40, look % 2 === 0 ? "ok" : "missing"), file(41, "ok")];

/** `edits` 回の編集への答えと、知らせが、`roll` の決めた順に届くところ。どれが間に合い、どれが途中だったかも、`roll` が決める。 */
function arrivals(edits: number, roll: (below: number) => number): SessionEvent[] {
  const arriving: { at: number; event: SessionEvent }[] = [];
  let owed = false;
  for (let edit = 1; edit <= edits; edit++) {
    const isSeen = roll(2) === 0;
    const disk = isSeen ? drawnDisk({ seen: seen(edit, ...stateOf(edit)) }) : looking(edit - 1);
    const line = { line: null, dropped: 0 };
    arriving.push({ at: edit + roll(6), event: { kind: "ran", view: shown(edit, disk), ...line } });
    owed ||= !isSeen;
    // 途中と答えたぶんは、そのあとに見えたときに知らせる。最後には、必ず見える。
    if (owed && (edit === edits || roll(2) === 0)) {
      owed = false;
      arriving.push({ at: edit + roll(6), event: { kind: "seen", change: told(edit, ...stateOf(edit)) } });
    }
  }
  return arriving.toSorted((a, b) => a.at - b.at).map(({ event }) => event);
}

test("答えと知らせがどの順で届いても、最後に出るのは、いちばん新しく見たもの", () => {
  for (let seed = 1; seed <= 3000; seed++) {
    const roll = dice(seed);
    const edits = 1 + roll(8);
    const { view: end } = arrivals(edits, roll).reduce((state, event) => sessionReducer(state, event), INITIAL_SESSION);
    expect(end?.asset_files, `seed ${seed}`).toEqual(stateOf(edits));
    expect(end?.looking, `seed ${seed}`).toBeUndefined();
  }
});
