import { expect, test } from "vitest";
import { audioClip } from "../test/clipFixtures";
import { AUDIO, SOURCE } from "../test/rules/cutClips";
import { songProject } from "../test/songTracks";
import { sound } from "../test/songRoll";
import { clipDrawing } from "./clipWave";
import { project, transport } from "../test/fixtures";
import type { Project } from "../types";
import { slotClipBeats, slotClipTime } from "./slotClipTime";
import { wholeOf } from "./waveWindow";

const waltz = project({ tempo: 97.5, transport: transport({ time_signature: { numerator: 3, denominator: 4 } }) });
const markers = [
  { frame: 0, beat: 0 },
  { frame: 6000, beat: 6 },
];

test("a clip in a slot is drawn with the tempo and the bars of the start of the song", () => {
  expect(slotClipTime(waltz, { id: 1, length_beats: 8 })).toEqual({ length: 8, tempo: 97.5 });
  const own = audioClip({ id: 1 });
  const audio = { ...own.audio, warp: { enabled: true, mode: "beats" as const, markers } };
  const lines = slotClipBeats(waltz, { ...own, audio }, wholeOf(6000));
  expect(lines.map(({ bar }) => bar)).toEqual([true, false, false, true, false, false, true]);
});

test("a placed clip is drawn with the tempo of its place, and is cut where its time runs out", () => {
  const song = { ...songProject([sound(1, 0, 4), sound(2, 8, 12), sound(3, 15.5, 16.5)]), tempo: 120 };
  const tempos = [
    { at: 8, bpm: 60 },
    { at: 16, bpm: 240 },
  ];
  const changing = { ...song, tempos };
  const drawn = (id: number, own: Project = changing, audio = AUDIO) => {
    const time = slotClipTime(own, { id, length_beats: 0.75 });
    return [time.tempo, clipDrawing(audio, SOURCE, time).cut];
  };
  // 1 秒の音。0.75 拍は、120 BPM で 0.375 秒、60 BPM で 0.75 秒、変わり目をまたぐと 0.5 + 0.0625 秒。
  expect([drawn(1), drawn(2), drawn(3)]).toEqual([
    [120, 0.375],
    [60, 0.75],
    [60, 0.5625],
  ]);
  // スロットのクリップと、変わらない曲は、曲の頭のテンポ。
  expect([drawn(9), drawn(2, song)]).toEqual([
    [120, 0.375],
    [120, 0.375],
  ]);
  // 音の途中から鳴らすなら、そこから数える。
  const late = { ...AUDIO, start: 12000, region: { start: 12000, end: 48000 } };
  expect(drawn(3, changing, late)).toEqual([60, 0.8125]);
  // 1 オクターブ上げると、ファイルを 2 倍の速さで読む。ワープを入れた音は、テンポによらない。
  expect(drawn(3, changing, { ...AUDIO, transpose: 12 })).toEqual([60, null]);
  const ends = [
    { frame: 0, beat: 0 },
    { frame: 48000, beat: 3 },
  ];
  const warp = { enabled: true, mode: "beats" as const, markers: ends };
  expect(drawn(3, changing, { ...AUDIO, warp })).toEqual([60, 0.25]);
});
