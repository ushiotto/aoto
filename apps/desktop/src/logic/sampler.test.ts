import { expect, test } from "vitest";
import { project, track } from "../test/fixtures";
import { asset, samplerDevice } from "../test/samplerFixture";
import {
  assetOf,
  chooseSample,
  clearSample,
  drumsNote,
  formatText,
  isPlace,
  samplerIn,
  samplerOf,
  searchAssets,
  secondsText,
  soundOf,
  type Source,
} from "./sampler";

const bass = track({ devices: [samplerDevice(40)] });
const kick = asset(40, "Kick 01.wav", "aa");

test("only an instrument that plays samples is a sampler", () => {
  expect(samplerIn(samplerDevice(40))?.sample).toBe(40);
  expect(samplerIn(samplerDevice(40, { instrument: "saw" }))).toBeNull();
  expect(track().devices.map((device) => samplerIn(device))).toEqual([null, null, null, null, null]);
});

test("only drums say that they make no sound yet, and how many pads wait", () => {
  expect(drumsNote(samplerDevice(40, { instrument: "drums" }))).toBe(
    "パッド 0 枚 (足す・直すのは、いまは CLI の pad-add など)",
  );
  expect(drumsNote(samplerDevice(40))).toBeNull();
  expect(track().devices.map((device) => drumsNote(device))).toEqual([null, null, null, null, null]);
});

test("the sound of a track is its sampler, the file it chose and what is in it", () => {
  const twin = asset(41, "Copy.wav", "aa");
  const song = project({ tracks: [bass, track({ id: 11 })], assets: [kick, twin] });
  const playing = (sample: number | null, device: Partial<Source> = {}) =>
    soundOf({ ...song, tracks: [track({ devices: [samplerDevice(sample, device)] })] }, 10);
  expect(playing(40)).toBe(soundOf(song, 10));
  const others = [playing(41), playing(40, { id: 1009 }), soundOf({ ...song, assets: [asset(40, "k", "bb")] }, 10)];
  expect(new Set([playing(40), ...others]).size).toBe(4);
  expect(playing(null)).toBeNull();
  expect(playing(40, { instrument: "saw" })).toBeNull();
  expect(samplerOf(song, 10)?.id).toBe(1001);
  expect(samplerOf(song, 11)).toBeNull();
  expect(soundOf({ ...song, assets: [] }, 10)).toBeNull();
  expect(soundOf(song, 11)).toBeNull();
  expect(soundOf(song, 99)).toBeNull();
  expect(assetOf(project(), 40)).toBeNull();
  expect(assetOf(song, null)).toBeNull();
});

test("choosing and clearing name the track and the file by id", () => {
  expect(chooseSample(bass, kick)).toEqual({ type: "track_set_sample", track: { id: 10 }, asset: { id: 40 } });
  expect(clearSample(bass)).toEqual({ type: "track_clear_sample", track: { id: 10 } });
});

test("a search needs every word, ignores case and width, and lists the newest first", () => {
  const files = [kick, asset(41, "SNARE_01.wav"), asset(42, "ガラス kick.wav"), asset(43, "Kick 02.wav")];
  const names = (typed: string) => searchAssets(files, typed).map(({ id }) => id);
  expect(names("")).toEqual([43, 42, 41, 40]);
  expect(names("  kick ")).toEqual([43, 42, 40]);
  expect(names("01 KICK")).toEqual([40]);
  expect(names("ｋｉｃｋ ｶﾞﾗｽ")).toEqual([42]);
  // Finder の書き方 (濁点が別の文字)。
  expect(searchAssets([asset(44, "ガ.wav".normalize("NFD"))], "ガ")).toHaveLength(1);
  expect(names("nothing")).toEqual([]);
});

test("a length and a format are written for people", () => {
  expect(secondsText(0.0125)).toBe("12.5 ms");
  expect(secondsText(1.23456)).toBe("1.235 s");
  expect(formatText(kick.source)).toBe("2 s · 48 kHz · ステレオ");
  expect(formatText({ ...kick.source, channels: 1, sample_rate: 44_100 })).toBe("2.177 s · 44.1 kHz · モノラル");
});

test("only the positions in the sound depend on which sound it is", () => {
  expect(isPlace("smp_loop_fade_ms")).toBe(true);
  expect(isPlace("smp_start")).toBe(true);
  expect(isPlace("smp_root")).toBe(false);
  expect(isPlace("level_db")).toBe(false);
});
