import { expect, test } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { placement } from "../test/songRoll";
import { slots, summaryOf } from "../test/summary";
import { BOUNCE_LIMITS } from "../parameters";
import type { BounceOrder, Job, Track } from "../types";
import {
  bounceLength,
  bounceOrder,
  bounceRequest,
  bounceUnready,
  canBounce,
  firstBounce,
  parseTurns,
  rechosen,
  type BounceChoices,
} from "./bounceOrder";

const RIFF = summaryOf(clip({ id: 50, name: "Riff", length_beats: 4 }));
const FILL = summaryOf(clip({ id: 51, name: "Fill", length_beats: 2 }));
const SCENES = [
  { id: 1, name: "" },
  { id: 2, name: "" },
  { id: 3, name: "" },
];
const song = { at: 1, list: [placement(60, 2, 8), placement(61, 8, 12)] };
const BOTH: Track = { ...track({ id: 10 }), clips: slots([null, RIFF, FILL]), song };
const CLIPS: Track = { ...BOTH, song: { at: 1, list: [] } };
const PLACED: Track = { ...BOTH, clips: slots([null, null, null]) };
const EMPTY: Track = { ...PLACED, song: { at: 1, list: [] } };
const VIEW = view({ project: project({ tempo: 120, scenes: SCENES, tracks: [BOTH] }) });
const on = (isSong: boolean) => ({ song: isSong, selected: { track: 10, scene: 3 }, rate: "output" as const });
const CHOICES: BounceChoices = {
  what: "clip",
  scene: 2,
  turns: 3,
  settled: false,
  replace: false,
  rate: "output",
};

const said = (change: Partial<BounceChoices>, own = BOTH) => bounceLength({ ...CHOICES, ...change }, own, VIEW);

test("the dialog begins with what the open page shows, and with the other one when that is empty", () => {
  const first = (own: Track, isSong: boolean) => {
    const { what, scene: at } = firstBounce(own, VIEW, on(isSong));
    return [what, at];
  };
  expect([first(BOTH, true), first(BOTH, false)]).toEqual([
    ["song", 3],
    ["clip", 3],
  ]);
  expect([first(CLIPS, true), first(PLACED, false), first(EMPTY, false)]).toEqual([
    ["clip", 3],
    ["song", null],
    ["song", null],
  ]);
  // 別のトラックの選択と、空のスロットは、使わない。
  const other = { ...on(false), selected: { track: 11, scene: 3 } };
  expect(firstBounce(BOTH, VIEW, other).scene).toBe(2);
  expect(firstBounce(BOTH, VIEW, { ...on(false), selected: { track: 10, scene: 1 } }).scene).toBe(2);
});

test("only the last turn needs turns before it", () => {
  expect(rechosen({ ...CHOICES, turns: 1 }, { settled: true }).turns).toBe(4);
  expect(rechosen(CHOICES, { settled: true }).turns).toBe(3);
  expect(rechosen({ ...CHOICES, turns: 1 }, { replace: true }).turns).toBe(1);
  const most = BOUNCE_LIMITS.turns;
  const typed = ["1", ` ${most} `, "0", String(most + 1), "1.5", "x", ""];
  expect(typed.map((text) => parseTurns(text))).toEqual([1, most, null, null, null, null, null]);
});

test("the length that will be written is said in beats and in time", () => {
  expect(said({})).toBe("12 拍 · 0:06.0");
  expect(said({ settled: true })).toBe("4 拍 · 0:02.0 (3 周鳴らして、最後の 1 周を書く)");
  expect(said({ what: "song" })).toBe("曲の頭から 12 拍 · 0:06.0 + 余韻");
  expect([said({ what: "song" }, CLIPS), said({ scene: null })]).toEqual([null, null]);
});

test("what cannot start says why", () => {
  const job: Job = { id: "00000000000000a1.9", kind: "import", state: "running", done_bytes: 0 };
  expect(bounceUnready(CHOICES, BOTH, null)).toBeNull();
  expect(bounceUnready(CHOICES, BOTH, job)).toContain("ほかの仕事");
  expect(bounceUnready({ ...CHOICES, what: "song" }, CLIPS, null)).toContain("曲に何も置いていません");
  expect(bounceUnready({ ...CHOICES, scene: null }, EMPTY, null)).toContain("クリップがありません");
  const roles = ["track", "audio", "return", "group"] as const;
  expect(roles.map((role) => canBounce({ ...BOTH, role }))).toEqual([true, true, false, false]);
});

test("the choices become the same request as the command line", () => {
  expect(bounceOrder(10, CHOICES)).toEqual({
    track: { id: 10 },
    what: { type: "clip", scene: { id: 2 }, turns: 3, settled: false },
    replace: false,
  });
  const order: BounceOrder = { track: { id: 10 }, what: { type: "song" }, replace: true, sample_rate: 44100 };
  expect(bounceOrder(10, { ...CHOICES, what: "song", replace: true, rate: "44100" })).toEqual(order);
  expect(bounceOrder(10, { ...CHOICES, scene: null })).toBeNull();
  expect(bounceRequest(order, VIEW, VIEW)).toEqual({
    op: "bounce",
    order,
    expected_document: VIEW.document,
    expected_revision: VIEW.revision,
  });
});

test("over a change of tempo the length of the song adds up its stretches, and a clip keeps the tempo of the start", () => {
  const changing = { ...VIEW, project: { ...VIEW.project, tempos: [{ at: 4, bpm: 60 }] } };
  const length = (what: "song" | "clip") => bounceLength({ ...CHOICES, what }, BOTH, changing);
  // 120 BPM の 4 拍 (2 秒) と、60 BPM の 8 拍 (8 秒)。
  expect(length("song")).toBe("曲の頭から 12 拍 · 0:10.0 + 余韻");
  expect(length("clip")).toBe("12 拍 · 0:06.0");
});
