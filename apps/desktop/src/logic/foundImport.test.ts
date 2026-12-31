import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { samplerDevice } from "../test/samplerFixture";
import type { SoundEntry } from "../types";
import type { Choice } from "./soundChoice";
import { foundTargets, importedText, slotOf, unusable, whyNotImport } from "./foundImport";

const SONG = project({
  tracks: [
    track({ id: 10, name: "Kick", devices: [samplerDevice(null)] }),
    track({ id: 12, name: "Voice", role: "audio", devices: [], clips: [clip({ id: 5 }), null] }),
  ],
});
const told = (selected: Parameters<typeof foundTargets>[1]) =>
  foundTargets(SONG, selected).map(({ label, into }) => [label, into]);
const ONLY = ["取り込むだけ", undefined];
const newAt = (scene: number) => [
  `新しいトラック › シーン ${String(scene)}`,
  { type: "new_audio_track", scene: { id: scene } },
];
const cutAt = (scene: number) => [
  `切り分ける › シーン ${String(scene)}`,
  { type: "sliced", scene: { id: scene }, by: { type: "hits" } },
];

const here = (one: SoundEntry): Choice => ({ sound: one, at: 0, state: "here" });

test("an empty slot of an audio track is a target by its name", () => {
  expect(told({ track: 12, scene: 2 })).toEqual([
    ["Voice › シーン 2", { type: "slot", track: { id: 12 }, scene: { id: 2 } }],
    newAt(2),
    cutAt(2),
    ONLY,
  ]);
});

test("a slot with a clip, or of a track for notes, is not", () => {
  expect(told({ track: 12, scene: 1 })).toEqual([newAt(1), cutAt(1), ONLY]);
  expect(told({ track: 10, scene: 2 })).toEqual([
    ["Kick › サンプラー", { type: "sampler", track: { id: 10 } }],
    newAt(2),
    cutAt(2),
    ONLY,
  ]);
});

test("a track with a wavetable takes the sound as its table", () => {
  const synth = track({ id: 10, name: "Teeth", devices: [samplerDevice(null, { instrument: "wavetable" })] });
  const [first] = foundTargets(project({ tracks: [synth] }), { track: 10, scene: 2 });
  expect(first).toMatchObject({ label: "Teeth › ウェーブテーブル", into: { type: "table", track: { id: 10 } } });
});

test("without a chosen slot, or with one that is gone, a new track begins at the first scene", () => {
  expect(told(null)).toEqual([newAt(1), cutAt(1), ONLY]);
  expect(told({ track: 99, scene: 99 })).toEqual([newAt(1), cutAt(1), ONLY]);
});

test("without a scene there is no new track", () => {
  expect(foundTargets(project({ tracks: [], scenes: [] }), null).map(({ what }) => what)).toEqual(["project"]);
});

test("a sound that cannot be imported says why", () => {
  const sound = { path: "/s/a.wav", folder: "/s", seen: "a", bytes: 1 };
  expect(unusable(here(sound))).toBeNull();
  expect(unusable({ ...here(sound), state: "unread" })).toBeNull();
  expect(unusable({ ...here(sound), state: "changed" })).toContain("変わって");
  expect(unusable(here({ ...sound, problem: "broken" }))).toContain("壊れている");
  expect(unusable(here({ ...sound, missing: true }))).toContain("フォルダが、いま読めません");
});

const failed = (lost: boolean) => ({ state: "failed" as const, why: { text: "ない", full: "", lost } });

test("an import waits for the file to be there, and for the one before it", () => {
  const sound: SoundEntry = { path: "/s/a.wav", folder: "/s", seen: "a", bytes: 1 };
  const choice: Choice = { sound, at: 0, state: "here" };
  expect(whyNotImport(choice, { state: "asking" }, false)).toBeNull();
  expect(whyNotImport(choice, failed(false), false)).toBeNull();
  expect(whyNotImport(choice, failed(true), true)).toBe("ない");
  expect(whyNotImport(choice, { state: "asking" }, true)).toContain("前の取り込み");
  expect(whyNotImport({ ...choice, state: "gone" }, { state: "asking" }, false)).toContain("見つかりません");
});

test("only a clip has a slot to show", () => {
  expect(slotOf({ asset: 1, track: 21, scene: 2 })).toEqual({ track: 21, scene: 2 });
  expect(slotOf({ asset: 1, track: 21 })).toBeNull();
  expect(slotOf({ asset: 1 })).toBeNull();
});

test("what was done is said by its target, and a kit by its slices", () => {
  const target = { what: "sliced", label: "切り分ける › シーン 1", title: "" } as const;
  const into = { type: "sliced", scene: { id: 1 }, by: { type: "hits" } } as const;
  expect(importedText({ ...target, into }, 10)).toBe("切り分けました: 10 枚");
  expect(importedText({ ...target, into })).toBe("取り込みました: 切り分ける › シーン 1");
  expect(importedText(target)).toBe("取り込みました");
});
