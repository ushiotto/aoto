import { expect, test } from "vitest";
import { audioClip, BREAK } from "../test/clipFixtures";
import { project } from "../test/fixtures";
import { clipSoundNote } from "./clipSoundNote";

const SOUND = audioClip({ id: 51 });

const heard = (start: number, state: "ready" | "missing") => {
  const moved = { ...SOUND, audio: { ...SOUND.audio, region: { start, end: 96_000 } } };
  const samples = [{ asset: BREAK.id, state, bytes: 100, broken_samples: 0 }];
  return clipSoundNote({ project: project({ assets: [BREAK] }), samples }, moved);
};

test("a region outside a shorter file is told apart from a sound that is ready", () => {
  expect(heard(47_999, "ready")).toContain("この音を鳴らします");
  expect(heard(48_000, "ready")).toContain("区間が、いまのファイルの終わりより後ろ");
  expect(heard(48_000, "missing")).toContain("見つからない");
});
