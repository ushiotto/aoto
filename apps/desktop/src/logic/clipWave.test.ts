import { expect, test } from "vitest";
import { audioClip, BREAK } from "../test/clipFixtures";
import { CLIP_REGIONS, halved, hitsIn, pictured, played } from "../test/clipRegions";
import { present } from "../test/present";
import type { AssetSource, AudioClip } from "../types";
import { clipDrawing, clipHandles, clipHandleText, clipNotes, clipRegions, clipTime } from "./clipWave";
import { NO_HITS } from "./warpJoin";
import { handleReading } from "./waveform";

const sound = (frames: number, rate = 48_000): AssetSource => ({ ...BREAK.source, frames, sample_rate: rate });
const audio = (change: Partial<AudioClip> = {}): AudioClip => ({ ...audioClip({ id: 1 }).audio, ...change });
const SECOND = sound(48_000);
/** 後ろ半分をくり返し、100 ms 重ねる。 */
const looped = (change: Partial<AudioClip> = {}) =>
  audio({ looping: true, loop_span: { start: 24_000, end: 48_000 }, loop_fade_ms: 100, ...change });
const time = { length: 4, tempo: 120 };
const notes = (from: AudioClip, source = SECOND, at = time) => clipNotes(from, source, at);
const handles = (from: AudioClip, source = SECOND) => clipHandles(from, source, 120);
const kinds = (from: AudioClip, source = SECOND) => handles(from, source).map(({ kind }) => kind);
/** ハンドルを、幅 300 px の枠で `x` px 動かしたときに、つまみが動くぶん。 */
const pull = (from: AudioClip, kind: string, x: number) =>
  handleReading(present(handles(from).find((one) => one.kind === kind)), x, 300)[0];
const at = (from: AudioClip, kind: string, source = SECOND) =>
  handles(from, source).find((handle) => handle.kind === kind)?.at;

test("the picture shows the frames the engine plays, joins the loop as it does, and fades as long as it does", () => {
  expect(CLIP_REGIONS.length).toBeGreaterThan(250);
  expect(CLIP_REGIONS.filter(({ audio: { warp } }) => warp?.enabled === true).length).toBeGreaterThan(70);
  for (const row of CLIP_REGIONS) {
    const source = sound(row.frames, row.rate);
    const { tempo } = row;
    const drawing = clipDrawing(row.audio, source, halved(row));
    const regions = clipRegions(row.audio, source, tempo, hitsIn(row));
    const found = [regions, clipTime(row.audio, source, { length: 1, tempo }), drawing] as const;
    expect(pictured(row, ...found)).toEqual(played(row));
  }
});

test("there is a handle only for what has an effect", () => {
  expect(kinds(audio())).toEqual(["start", "end", "begin", "fade-in", "fade-out"]);
  expect(kinds(looped())).toEqual(["start", "end", "begin", "loop-start", "loop-end", "fade-in", "fade"]);
  // くり返さないループ: 端は掴んで直せる。重ねる長さは、効かない。
  expect(kinds(looped({ start: 47_999, loop_span: { start: 0, end: 10 } }))).toEqual([
    "start",
    "end",
    "begin",
    "loop-start",
    "loop-end",
    "fade-in",
    "fade-out",
  ]);
  // 区間がファイルの外: 区間だけを直せる。
  expect(kinds(audio({ region: { start: 50_000, end: 60_000 } }))).toEqual(["start", "end"]);
});

test("a fade handle stands where the fade ends, in the file, however fast the file is read", () => {
  const faded = audio({ start: 12_000, fade_in_ms: 100, fade_out_ms: 200 });
  expect(at(faded, "begin")).toBe(0.25);
  expect(at(faded, "fade-in")).toBeCloseTo(0.35);
  expect(at(faded, "fade-out")).toBeCloseTo(0.8);
  // 1 オクターブ上では、同じ時間に 2 倍読む。
  expect(at({ ...faded, transpose: 12 }, "fade-in")).toBeCloseTo(0.45);
  expect(at({ ...faded, transpose: 11, fine: 100 }, "fade-out")).toBeCloseTo(0.6);
  expect(at(looped(), "fade")).toBeCloseTo(0.9);
});

test("a handle outside a file that became shorter stays inside the picture", () => {
  const outside = audio({ region: { start: 50_000, end: 60_000 } });
  expect(handles(outside).map((handle) => handle.at)).toEqual([1, 1]);
});

test("dragging a fade by its width in the picture sets the time that width sounds", () => {
  expect(pull(audio(), "start", 150)).toBe(0.5);
  // 枠いっぱいで 1 秒。つまみ 1 本ぶんも 1 秒。
  expect(pull(audio(), "fade-in", 30)).toBeCloseTo(0.1);
  expect(pull(audio(), "fade-out", 30)).toBeCloseTo(-0.1);
  expect(pull(audio({ transpose: 12 }), "fade-in", 30)).toBeCloseTo(0.05);
  // 重ねる長さは、ファイルの中の長さ。
  expect(pull(looped({ transpose: 12 }), "fade", 30)).toBeCloseTo(-0.1);
});

test("under warp a fade covers, and is dragged by, the part of the file heard in its time", () => {
  // 1 秒のファイルが、2 拍 (120 BPM で 1 秒) ではなく 1 拍 (0.5 秒) で鳴る。
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 48_000, beat: 1 },
  ];
  const fast = audio({ fade_in_ms: 100, fade_out_ms: 200, warp: { enabled: true, mode: "beats", markers } });
  expect(at(fast, "fade-in")).toBeCloseTo(0.2);
  expect(at(fast, "fade-out")).toBeCloseTo(0.6);
  expect(pull(fast, "fade-in", 30)).toBeCloseTo(0.05);
  expect(pull(fast, "fade-out", 30)).toBeCloseTo(-0.05);
  expect(notes(fast, SECOND, { length: 1, tempo: 120 })).toEqual([]);
  expect(notes(fast, SECOND, { length: 0.5, tempo: 120 })[0]).toContain("1 拍要ります");
  // 10 分の音は、120 BPM で 1,200 拍: ノートのクリップより長くても、音のクリップには入る。
  const ten = { start: 0, end: 28_800_000 };
  const [fits] = notes(audio({ start: 0, region: ten }), sound(ten.end), { length: 1024, tempo: 120 });
  expect(fits).toContain("1200 拍要ります");
  // 3 時間の音は、21,600 拍: クリップには入らないので、伸ばすことは勧めない。
  const whole = { start: 0, end: 518_400_000 };
  const [long] = notes(audio({ start: 0, region: whole }), sound(whole.end), { length: 16_384, tempo: 120 });
  expect(long).toContain("終わりまでは 21600 拍で、クリップの上限 (16384 拍) を超えます");
  expect(long).not.toContain("要ります");
  expect(clipDrawing(fast, SECOND, { length: 0.5, tempo: 174 }).cut).toBeCloseTo(0.5);
});

test("a stretched loop shows the overlap that sounds, and its handle stands there", () => {
  // 2 秒のファイルが、1 秒で鳴る。ループは後ろの 1 秒。
  const source = sound(96_000);
  const markers = [
    { frame: 0, beat: 0 },
    { frame: 96_000, beat: 2 },
  ];
  const loop = { looping: true, loop_span: { start: 48_000, end: 96_000 }, loop_fade_ms: 100 };
  const fast = audio({ ...loop, region: { start: 0, end: 96_000 }, warp: { enabled: true, mode: "beats", markers } });
  const none = NO_HITS;
  const joined = clipDrawing(fast, source, time, none).fades.find(({ what }) => what === "join");
  // 40 ms のあいだに、ファイルの 80 ms を読む。
  expect(present(joined).from).toBeCloseTo(0.96);
  const fade = present(clipHandles(fast, source, 120, none).find(({ kind }) => kind === "fade"));
  expect([fade.at.toFixed(3), fade.value, fade.pull(0.01).toFixed(4)]).toEqual(["0.960", 100, "-0.0100"]);
  const lower = present(
    clipHandles({ ...fast, transpose: -12 }, source, 120, none).find(({ kind }) => kind === "fade"),
  );
  expect(lower.pull(0.01)).toBeCloseTo(-0.005, 4);
  expect(clipNotes(fast, source, time, none)).toEqual([expect.stringContaining("実際は 40 ms")]);
  // 頭の 10 ms 手前の打音のあとから。
  expect(clipNotes(fast, source, time, { ...NO_HITS, onsets: [47_520] })).toEqual([
    expect.stringContaining("実際は 6"),
  ]);
  // 区間の頭がすぐ手前にあって足りないのは、伸び縮みさせなくても同じ。
  const near = (start: number) => ({ ...fast, region: { start, end: 96_000 }, start });
  expect(clipNotes(near(47_520), source, time, none)).toEqual([
    expect.stringContaining("実際は 10 ms (ループの長さと"),
  ]);
  expect(clipNotes(near(47_990), source, time, none)).toEqual([expect.stringContaining("音量を短く下げて")]);
  // ワープを切れば、設定のとおり。
  const off = { ...fast, warp: { enabled: false, mode: "beats" as const, markers } };
  expect(clipNotes(off, source, time, none)).toEqual([]);
  expect(present(clipDrawing(off, source, time, none).fades[0]).from).toBeCloseTo(0.95);
});

/** 前の半分は 1 拍 (0.5 秒)、後ろの半分は 2 拍 (1 秒)。 */
const uneven = audio({
  fade_in_ms: 400,
  fade_out_ms: 900,
  warp: {
    enabled: true,
    mode: "beats",
    markers: [
      { frame: 0, beat: 0 },
      { frame: 24_000, beat: 1 },
      { frame: 48_000, beat: 3 },
    ],
  },
});
const seconds = (kind: string, x: number) => present(pull(uneven, kind, x));
const longer = {
  "fade-in": (x: number) => ({ ...uneven, fade_in_ms: 400 + seconds("fade-in", x) * 1000 }),
  "fade-out": (x: number) => ({ ...uneven, fade_out_ms: 900 + seconds("fade-out", x) * 1000 }),
};
const DRAGS = (["fade-in", "fade-out"] as const).flatMap((kind) => [-90, -30, 15, 60, 90].map((x) => ({ kind, x })));

test("where the speed changes on the way, a dragged fade ends where the pointer is", () => {
  for (const { kind, x } of DRAGS)
    expect(present(at(longer[kind](x), kind)) - present(at(uneven, kind)), `${kind} ${x}`).toBeCloseTo(x / 300);
  // 40% から 60% へ: マーカーまでの 0.1 秒と、その先の 0.2 秒。
  expect(seconds("fade-in", 60)).toBeCloseTo(0.3);
  expect(seconds("fade-in", 0)).toBe(0);
});

test("what will not sound as it is set is said, with what to do", () => {
  expect(notes(audio(), SECOND, { length: 2, tempo: 120 })).toEqual([]);
  expect(notes(audio({ region: { start: 48_000, end: 60_000 } }))[0]).toContain("鳴りません");
  expect(notes(audio({ region: { start: 100, end: 200 }, start: 300 }))[0]).toContain("区間の頭から");
  expect(notes(looped({ start: 47_999, loop_span: { start: 0, end: 10 } }))[0]).toContain("くり返しません");
  expect(notes(looped({ region: { start: 0, end: 100 } }))[0]).toContain("くり返しません");
  expect(notes(looped({ loop_fade_ms: 900 }))[0]).toContain("500 ms");
  expect(notes(looped({ loop_span: { start: 0, end: 48_000 } }))[0]).toContain("音量を短く下げて");
  expect(notes(looped())).toEqual([]);
});

test("a clip shorter than its sound says how long it would have to be, and shows where it is cut", () => {
  const short = { length: 1, tempo: 120 };
  expect(notes(audio(), SECOND, short)[0]).toContain("1 拍で切れます");
  expect(notes(audio(), SECOND, short)[0]).toContain("2 拍");
  expect(clipDrawing(audio(), SECOND, short).cut).toBeCloseTo(0.5);
  expect(clipDrawing(audio({ transpose: 12 }), SECOND, short).cut).toBeNull();
  expect(clipDrawing(audio(), SECOND, { length: 2, tempo: 120 }).cut).toBeNull();
  expect(clipDrawing(audio(), SECOND, { length: 2, tempo: 121 }).cut).toBeCloseTo(0.99174);
  // 高くした音は速く進む: 1 拍 (0.5 秒) で、2 秒のファイルの 1 秒ぶん。
  expect(
    clipDrawing(audio({ transpose: 12, region: { start: 0, end: 96_000 } }), sound(96_000), short).cut,
  ).toBeCloseTo(0.5);
  // くり返すクリップは、いつまでも鳴る。
  expect(clipDrawing(looped(), SECOND, short).cut).toBeNull();
});

test("the fades are drawn over the part they change", () => {
  const faded = clipDrawing(audio({ fade_in_ms: 100, fade_out_ms: 200 }), SECOND, time);
  expect(faded.played).toEqual({ from: 0, to: 1 });
  expect(faded.fades.map(({ from, to }) => [from.toFixed(2), to.toFixed(2)])).toEqual([
    ["0.00", "0.10"],
    ["0.80", "1.00"],
  ]);
  // 1 ms の、ひとりでに付く端は、描かない。
  expect(clipDrawing(audio(), SECOND, time).fades).toEqual([]);
  expect(clipDrawing(looped({ fade_in_ms: 1000 }), SECOND, time).fades[0]).toEqual({ what: "rise", from: 0, to: 1 });
});

test("a place is spoken in time and as the frame the command line takes", () => {
  const [, end] = handles(audio({ region: { start: 0, end: 24_000 } }));
  expect(clipHandleText(present(end), SECOND)).toBe("500 ms (フレーム 24000)");
  const fade = handles(looped()).find(({ kind }) => kind === "fade");
  expect(clipHandleText(present(fade), SECOND)).toBe("100 ms");
});
