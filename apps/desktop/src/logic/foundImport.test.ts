import { expect, test } from "vitest";
import { clip, project, track } from "../test/fixtures";
import { samplerDevice } from "../test/samplerFixture";
import type { ImportTarget, SoundEntry } from "../types";
import type { Choice } from "./soundChoice";
import { foundTargets, landedAt, unusable } from "./foundImport";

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

const here = (one: SoundEntry): Choice => ({ sound: one, at: 0, state: "here" });

test("an empty slot of an audio track is a target by its name", () => {
  expect(told({ track: 12, scene: 2 })).toEqual([
    ["Voice › シーン 2", { type: "slot", track: { id: 12 }, scene: { id: 2 } }],
    newAt(2),
    ONLY,
  ]);
});

test("a slot with a clip, or of a track for notes, is not", () => {
  expect(told({ track: 12, scene: 1 })).toEqual([newAt(1), ONLY]);
  expect(told({ track: 10, scene: 2 })).toEqual([
    ["Kick › サンプラー", { type: "sampler", track: { id: 10 } }],
    newAt(2),
    ONLY,
  ]);
});

test("without a chosen slot, or with one that is gone, a new track begins at the first scene", () => {
  expect(told(null)).toEqual([newAt(1), ONLY]);
  expect(told({ track: 99, scene: 99 })).toEqual([newAt(1), ONLY]);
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

const audio = (id: number) => track({ id, role: "audio", devices: [] });

test("the slot a sound landed in is the named one, or the new track's", () => {
  const before = project({ tracks: [audio(12)] });
  const after = project({ tracks: [audio(12), track({ id: 20 }), audio(19), audio(21), track({ id: 22 })] });
  const landed = (into?: ImportTarget) => landedAt(before, after, into);
  expect(landed({ type: "slot", track: { id: 12 }, scene: { id: 1 } })).toEqual({ track: 12, scene: 1 });
  // 写しているあいだに、ほかのトラック (19) も足されていた。取り込みは、いつも終わりに足す。
  expect(landed({ type: "new_audio_track", scene: { id: 2 } })).toEqual({ track: 21, scene: 2 });
  expect(landedAt(before, before, { type: "new_audio_track", scene: { id: 2 } })).toBeNull();
  expect(landed({ type: "sampler", track: { id: 12 } })).toBeNull();
  expect(landed()).toBeNull();
});
