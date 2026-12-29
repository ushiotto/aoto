import { expect, test } from "vitest";
import { present } from "../test/present";
import { project, track, view } from "../test/fixtures";
import {
  choicesIn,
  exportOrder,
  exportRequest,
  FIRST_CHOICES,
  fromLoop,
  parseBars,
  parseSeconds,
  positionText,
  rateOf,
  sceneIn,
  parsePeak,
  suggestedName,
  unready,
} from "./exportOrder";

const ON = { scene: 2, rate: "48000" } as const;
const OUT = "/music/a.wav";

test("the first choices are what the command line does with --song alone", () => {
  expect(exportOrder(FIRST_CHOICES, ON, OUT)).toEqual({
    out: OUT,
    what: { type: "song" },
    click: false,
    sample_rate: 48000,
    format: "f32",
  });
});

test("only what was chosen goes into the order", () => {
  const bar = { bar: 9, beat: 1, tick: 0 };
  const song = { ...FIRST_CHOICES, from: 0, to: bar, tail: "silent", limit: 5, click: true, format: "i24" } as const;
  expect(exportOrder(song, ON, OUT)).toMatchObject({
    what: { type: "song", from: 0, to: bar },
    tail: { type: "silent", limit: 5 },
    click: true,
    format: "i24",
  });
  const scene = { ...song, what: "scene", bars: 8, tail: "seconds", seconds: 1.5 } as const;
  const order = exportOrder(scene, ON, OUT);
  expect(order).toMatchObject({
    what: { type: "launched", scene: { id: 2 }, bars: 8 },
    tail: { type: "seconds", seconds: 1.5 },
  });
  expect(exportOrder(scene, { ...ON, scene: null }, OUT)).toBeNull();
  const playing = present(exportOrder({ ...scene, what: "playing" }, ON, OUT));
  expect(playing.what).toEqual({ type: "playing", bars: 8 });
  expect(exportRequest(playing)).toEqual({ op: "export", order: playing });
});

test("the rate is the chosen one, else the one of the output, else 48 kHz", () => {
  expect(rateOf(FIRST_CHOICES, 44100)).toBe("44100");
  expect(rateOf(FIRST_CHOICES, 192000)).toBe("48000");
  expect(rateOf(FIRST_CHOICES, null)).toBe("48000");
  expect(rateOf({ ...FIRST_CHOICES, rate: "96000" }, 44100)).toBe("96000");
});

test("a range and a scene of one document are not used in another", () => {
  const chosen = { ...FIRST_CHOICES, document: "a.1", scene: 3, from: 4, to: 8, format: "i16" } as const;
  expect(choicesIn(chosen, "a.1")).toBe(chosen);
  expect(choicesIn(chosen, "a.2")).toEqual({ ...chosen, document: "a.2", scene: null, from: null, to: null });
});

test("the scene is the chosen one, else the selected one, else the first, and never one that is gone", () => {
  const seen = view();
  const [first, second] = [1, 2];
  expect(seen.project.scenes.map(({ id }) => id)).toEqual([first, second]);
  expect(sceneIn({ ...FIRST_CHOICES, scene: second }, first, seen)).toBe(second);
  expect(sceneIn({ ...FIRST_CHOICES, scene: 999 }, second, seen)).toBe(second);
  expect(sceneIn(FIRST_CHOICES, 999, seen)).toBe(first);
  expect(sceneIn(FIRST_CHOICES, null, view({ project: project({ scenes: [] }) }))).toBeNull();
});

test("what cannot be written is said before a file is asked for", () => {
  const job = { id: "a.1", kind: "export", state: "running", done_bytes: 0 } as const;
  const empty = view({ project: project({ tracks: [track()] }) });
  expect(unready({ ...FIRST_CHOICES, what: "scene" }, empty, job)).toContain("ほかの書き出し");
  expect(unready({ ...FIRST_CHOICES, what: "scene" }, empty, null)).toBeNull();
  expect(unready(FIRST_CHOICES, empty, null)).toContain("曲が空");
  expect(unready({ ...FIRST_CHOICES, to: 4 }, empty, null)).toBeNull();
  const playing = { ...FIRST_CHOICES, what: "playing" } as const;
  const { runtime } = empty;
  const launched = (action: (typeof runtime.requests)[number]["action"]) =>
    view({
      runtime: {
        ...runtime,
        requests: [{ track: 10, launch: 1, action, quantize: "none", seeks: 0, follows: false, moved: null }],
      },
    });
  expect(unready(playing, view({ runtime: { ...runtime, requests: [] } }), null)).toContain("何も鳴っていません");
  expect(unready(playing, launched({ type: "stop" }), null)).toContain("何も鳴っていません");
  expect(unready(playing, launched({ type: "start", clip: 20 }), null)).toBeNull();
});

test("numbers are read as they are typed, and nothing else is", () => {
  expect([" 8 ", "0", "1.5", "-1", "x", ""].map((typed) => parseBars(typed))).toEqual([
    8,
    null,
    null,
    null,
    null,
    null,
  ]);
  expect(["1.5", "0", "60", "1e3", ""].map((typed) => parseSeconds(typed))).toEqual([1.5, null, 60, null, null]);
});

test("a position is shown as bar, beat and tick, and an open end as nothing", () => {
  const signature = { numerator: 4, denominator: 4 };
  expect(positionText(null, signature)).toBe("");
  expect(positionText(5.5, signature)).toBe("2:2:240");
  expect(positionText({ bar: 9, beat: 1, tick: 0 }, signature)).toBe("9:1:000");
  expect(fromLoop({ enabled: false, start: 4, end: 8 })).toEqual({ from: 4, to: 8 });
});

test("the peak and the dither go into the order only where they are asked for and mean something", () => {
  const chosen = { ...FIRST_CHOICES, normalize: true, peak: -0.5, dither: true };
  expect(exportOrder({ ...chosen, format: "i16" }, ON, OUT)).toMatchObject({ normalize: -0.5, dither: true });
  const float = exportOrder(chosen, ON, OUT);
  expect(float).toMatchObject({ normalize: -0.5 });
  expect(float).not.toHaveProperty("dither");
  expect(exportOrder({ ...FIRST_CHOICES, peak: -6 }, ON, OUT)).not.toHaveProperty("normalize");
});

test.each([
  ["-1", -1],
  [" -0.25 ", -0.25],
  ["0", 0],
  ["-60", -60],
  ["-60.01", null],
  ["0.1", null],
  ["-", null],
  ["", null],
])("a typed peak %s is read as %s", (typed, peak) => {
  expect(parsePeak(typed)).toBe(peak);
});

test("the suggested file stands beside the project", () => {
  expect(suggestedName("/music/night.aoto", false)).toBe("/music/night.wav");
  expect(suggestedName(null, false)).toBe("untitled.wav");
  expect(suggestedName("/music/night.aoto", true)).toBe("/music/night stems");
  expect(suggestedName(null, true)).toBe("untitled stems");
});
