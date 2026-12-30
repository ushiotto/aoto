import { describe, expect, it } from "vitest";
import type { ExportOrder } from "../types";
import { exportWords } from "./cliExport";

const SOUND = { out: "/a.wav", click: false, sample_rate: 48000, format: "f32" } as const;
const words = (order: Partial<ExportOrder> & Pick<ExportOrder, "what">) =>
  exportWords({ ...SOUND, ...order }).join(" ");

describe("exportWords", () => {
  it("writes the range of the song only where it is given", () => {
    const sound = "--sample-rate=48000 --format=f32";
    expect(words({ what: { type: "song" } })).toBe(`--song ${sound}`);
    expect(words({ what: { type: "song", from: 2.5, to: { bar: 3, beat: 1, tick: 0 } } })).toBe(
      `--song --from=2.5 --to=3:1:0 ${sound}`,
    );
  });

  it("writes the tail of anything, and its limit when it waits for silence", () => {
    const what = { type: "playing", bars: 1 } as const;
    const sound = "--sample-rate=48000 --format=f32";
    expect(words({ what, tail: { type: "seconds", seconds: 2.5 } })).toBe(`--bars=1 --tail=2.5 ${sound}`);
    expect(words({ what, tail: { type: "seconds", seconds: 0 } })).toBe(`--bars=1 ${sound}`);
    expect(words({ what, tail: { type: "silent", limit: 60 } })).toBe(
      `--bars=1 --tail=silent --tail-limit=60 ${sound}`,
    );
  });

  it("writes the scene before the clips, in their order", () => {
    const clips = [
      { track: 2, scene: 1 },
      { track: { id: 3 }, scene: { id: 9 } },
    ];
    expect(words({ what: { type: "launched", scene: 1, clips, bars: 4 } })).toBe(
      "--bars=4 --scene 1 --clip 2 1 --clip id:3 id:9 --sample-rate=48000 --format=f32",
    );
    expect(words({ what: { type: "launched", bars: 4 } })).toBe("--bars=4 --sample-rate=48000 --format=f32");
  });

  it("writes the seed (also 0) and the click only when they are chosen", () => {
    const what = { type: "playing", bars: 1 } as const;
    expect(words({ what, seed: 0, click: true, format: "i16" })).toBe(
      "--bars=1 --seed=0 --click --sample-rate=48000 --format=i16",
    );
    expect(words({ what, stems: true })).toBe("--bars=1 --sample-rate=48000 --format=f32 --stems");
    expect(words({ what, format: "i24", stems: true, normalize: -1.5, dither: true })).toBe(
      "--bars=1 --sample-rate=48000 --format=i24 --stems --normalize=-1.5 --dither",
    );
    expect(words({ what, lufs: -14, true_peak: -1 })).toBe(
      "--bars=1 --sample-rate=48000 --format=f32 --lufs=-14 --true-peak=-1",
    );
    expect(words({ what, normalize: 0, dither: false })).toBe(
      "--bars=1 --sample-rate=48000 --format=f32 --normalize=0",
    );
    expect(words({ what, stems: false })).toBe("--bars=1 --sample-rate=48000 --format=f32");
  });
});
