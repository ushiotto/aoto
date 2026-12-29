import { describe, expect, it } from "vitest";
import type { ExportOrder } from "../types";
import { exportWords } from "./cliExport";

const SOUND = { out: "/a.wav", click: false, sample_rate: 48000, format: "f32" } as const;
const words = (order: Partial<ExportOrder> & Pick<ExportOrder, "what">) =>
  exportWords({ ...SOUND, ...order }).join(" ");

describe("exportWords", () => {
  it("writes the song with its tail", () => {
    expect(words({ what: { type: "song", tail: 2.5 } })).toBe("--song --tail=2.5 --sample-rate=48000 --format=f32");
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
  });
});
