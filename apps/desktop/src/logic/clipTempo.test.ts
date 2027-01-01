// 聞こえたテンポ: 尋ねる順、使うときに送るもの、言うこと。
import { expect, test } from "vitest";
import { present } from "../test/present";
import { AT, REFS, warpSong } from "../test/warpFixtures";
import type { ClipTempo, Project, TempoOffer } from "../types";
import { commandsOf, isFromNow } from "./action";
import {
  applyTempo,
  createTempoAsker,
  heardTitle,
  offerFace,
  tempoDetail,
  tempoKey,
  tempoText,
  type TempoAnswer,
} from "./clipTempo";
import { soundClipIn } from "./clips";

const keyOf = (song: Project) => tempoKey(song, present(soundClipIn(song, 51)).clip);
const SONG = warpSong(null);
const WISH = { at: AT, key: keyOf(SONG) };
const ALL: TempoOffer = { from: "estimate", bpm: 174, first_frame: 4800, length_beats: 32 };

const heard = (change: Partial<ClipTempo>): ClipTempo => ({
  asset: 70,
  content: { bytes: 1, sha256: "a" },
  span: { start: 0, end: 48_000 },
  sample_rate: 48_000,
  estimate: { state: "known", bpm: 174.03, half: 87.015, double: 348.06, first_frame: 6336, steady: true },
  offers: [],
  ...change,
});

test("an offer becomes one edit, with only what it names", () => {
  const action = applyTempo(WISH, ALL);
  expect(isFromNow(action)).toBe(true);
  expect(commandsOf(action, SONG)).toEqual([
    { type: "clip_set_warp_tempo", ...REFS, bpm: 174 },
    { type: "clip_set_start", ...REFS, frame: 4800 },
    { type: "clip_set_length", ...REFS, beats: 32 },
  ]);
  expect(commandsOf(applyTempo(WISH, { from: "name", bpm: 87 }), SONG)).toEqual([
    { type: "clip_set_warp_tempo", ...REFS, bpm: 87 },
  ]);
});

test("an offer made for a clip that has changed since sends nothing", () => {
  const action = applyTempo(WISH, ALL);
  expect(commandsOf(action, warpSong())).toEqual([]);
  expect(commandsOf(action, { ...SONG, tracks: [] })).toEqual([]);
  expect(keyOf(warpSong())).not.toBe(WISH.key);
});

const wish = (clip: number) => ({ at: { ...AT, clip }, key: String(clip) });

test("one is asked at a time, and only the newest wish is asked and told", async () => {
  const asked: { clip: number; answer: (tempo: ClipTempo | null) => void }[] = [];
  const told: TempoAnswer[] = [];
  const want = createTempoAsker(
    ({ clip }) =>
      new Promise((answer) => {
        asked.push({ clip, answer });
      }),
    (answer) => {
      told.push(answer);
    },
  );
  const turn = async (at: number) => {
    present(asked[at]).answer(heard({ asset: at }));
    // 答えを待つ側が、次を尋ねるまで。
    await Array.from({ length: 5 }).reduce<Promise<void>>((before) => before.then(() => before), Promise.resolve());
  };
  want(wish(1));
  want(wish(2));
  want(wish(3));
  expect(asked.map(({ clip }) => clip)).toEqual([1]);
  await turn(0);
  expect(asked.map(({ clip }) => clip)).toEqual([1, 3]);
  await turn(1);
  expect(told.map(({ key }) => key)).toEqual(["3"]);
  want(wish(4));
  want(null);
  await turn(2);
  expect(told).toHaveLength(1);
});

test("what was heard, and what was not, is said in words", () => {
  expect(tempoText(heard({}))).toBe("聞こえたテンポ 174 BPM、1 拍め 0.132 秒");
  expect(
    tempoText(heard({ estimate: { state: "known", bpm: 90.26, half: 45.13, double: 180.52, steady: false } })),
  ).toBe("聞こえたテンポ 90.3 BPM (ゆれる。平均)、1 拍めは分からない");
  expect(
    tempoText(heard({ estimate: { state: "unknown", why: { reason: "torn", one: 120, other: 160.55 } } })),
  ).toContain("(120 と 160.6)");
  expect(tempoDetail(heard({ named_bpm: 87 }))).toBe("ファイルの名前では 87 BPM。半分は 87、倍は 348.1 BPM");
  expect(heardTitle("欄", null)).toBe("欄");
  expect(heardTitle("欄", heard({}))).toBe("欄。聞こえたテンポ 174 BPM、1 拍め 0.132 秒");
  expect(offerFace(ALL).title).toBe(
    "もとのテンポを 174 BPM にする。1 拍めから鳴らす。長さは 32 拍にする。取り消しは 1 回",
  );
  expect(offerFace({ from: "name", bpm: 87 })).toEqual({
    text: "名前の 87 BPM を使う",
    title: "もとのテンポを 87 BPM にする。始まりはそのまま。長さとループはそのまま。取り消しは 1 回",
  });
});
