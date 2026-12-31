// ファイルを扱う依頼は、押したときに見ていた文書と相手が、送る直前にもそのままのときだけ送る。
import { expect, test } from "vitest";
import { samplerDevice } from "../test/samplerFixture";
import { drumTrack, padOn } from "../test/padFixture";
import { clip, clipsIn, project, scenesOf, track, view } from "../test/fixtures";
import type { Clip, Project } from "../types";
import type { Source } from "./sampler";
import { objection, stated, type Aim } from "./premiseFiles";

const asset = (sha256: string) => ({
  id: 70,
  source: { name: "a.wav", content: { bytes: 1, sha256 }, channels: 1, sample_rate: 48_000, frames: 1 },
});
/** 音 `sample` (アセット 70 の中身は `content`) を鳴らすサンプラー。 */
const playing = (sample: number | null, content = "a", device: Partial<Source> = {}): Project => ({
  ...project({ tracks: [track({ id: 10, devices: [samplerDevice(sample, device)] })] }),
  // 71 は、70 と同じ中身。
  assets: [asset(content), { ...asset("a"), id: 71 }],
});

const JOURNAL = "00000000000000c1.0";
const LEFT = {
  journal: JOURNAL,
  path: null,
  bytes: 1,
  modified_ms: 0,
  current: false,
} as const;
const FILES = view({ project: playing(70), recovery: [LEFT] });
const ON_DOCUMENT: Aim[] = [
  { op: "new" },
  { op: "open" },
  { op: "save" },
  { op: "quit", discard: false },
  { op: "recover", journal: JOURNAL },
  { op: "recovery_discard", journal: JOURNAL },
  { op: "asset_import" },
  { op: "asset_locate", asset: { id: 70 } },
  { op: "asset_verify" },
  { op: "asset_unused" },
  { op: "asset_purge" },
  { op: "asset_restore" },
  { op: "asset_collect", folder: "/tmp" },
  { op: "take_discard", take: JOURNAL },
  { op: "preset_save", name: "Bass", track: 1 },
  { op: "preset_load", name: "Bass", track: 1 },
  { op: "preset_rename", seen: "a1", from: "Bass", to: "Low" },
  { op: "preset_delete", seen: "a1", name: "Bass" },
  { op: "library_set", folder: null },
  { op: "bounce", order: { track: { id: 7 }, what: { type: "song" }, replace: false } },
  {
    op: "table_cut",
    order: {
      source: { type: "asset", asset: { id: 70 } },
      track: { id: 7 },
      cycle: { type: "pitch" },
      waves: 64,
      fade: 0.125,
    },
  },
];

test.each(ON_DOCUMENT)("$op is about the document that was seen, not about a copy with the same names", (aim) => {
  expect(objection(aim, FILES, { ...FILES, revision: 9 })).toBeNull();
  expect(objection(aim, FILES, { ...FILES, document: "00000000000000a1.7" })).toContain("別の文書");
});

test("a file request also needs its target: the same content under the same number, the work still left", () => {
  const locate: Aim = { op: "asset_locate", asset: { id: 70 } };
  expect(objection(locate, FILES, { ...FILES, project: playing(70, "b") })).toContain("別の中身");
  expect(objection(locate, FILES, { ...FILES, project: { ...playing(70), assets: [] } })).toContain("別の中身");
  // 番号では、何を見ていたかが分からない。
  expect(objection({ op: "asset_locate", asset: 1 }, FILES, FILES)).not.toBeNull();
  const { recovery: _, ...none } = FILES;
  for (const op of ["recover", "recovery_discard"] as const) {
    expect(objection({ op, journal: JOURNAL }, FILES, none)).toContain("残っていません");
    expect(objection({ op, journal: JOURNAL }, none, FILES)).toContain("残っていません");
  }
});

const song = (filled: readonly number[], note = 60) => {
  const scenes = scenesOf(3);
  const voice = track({ id: 9, role: "audio", clips: clipsIn(scenes, filled) });
  return view({ project: project({ scenes, tracks: [voice, drumTrack([padOn(20, note, null)])] }) });
};

test("several files need every place they were shown to take, and no other", () => {
  const files = ["/a.wav", "/b.wav"];
  const down: Aim = {
    op: "assets_import",
    order: { files, into: { type: "slots", track: { id: 9 }, scene: { id: 1 } } },
  };
  const up: Aim = { op: "assets_import", order: { files, into: { type: "pads", track: { id: 10 }, note: 36 } } };
  const seen = song([]);
  expect([objection(down, seen, song([3])), objection(up, seen, song([], 38))]).toEqual([null, null]);
  expect(objection(down, seen, song([2]))).toContain("空きが、見ていたときと変わっています");
  expect(objection(up, seen, song([], 37))).toContain("空きが、見ていたときと変わっています");
  const kick = view({ project: { ...seen.project, tracks: [drumTrack([padOn(20, 60, null)], "kick")] } });
  expect(objection(up, seen, kick)).toContain("空きが、見ていたときと変わっています");
  expect(objection(down, seen, view({ project: project({ tracks: [] }) }))).not.toBeNull();
  expect(objection({ op: "assets_import", order: { files } }, seen, song([1, 2, 3]))).toBeNull();
});

test("only a request whose premises hold can be sent as stated", () => {
  const request = { op: "asset_import", path: "/tmp/a.wav" } as const;
  expect(stated(request, FILES, FILES)).toBe(request);
  expect(stated(request, FILES, { ...FILES, document: "00000000000000a1.7" })).toBeNull();
});

const holding = (...clips: Clip[]) =>
  view({ project: project({ tracks: [track({ clips: [clips[0] ?? null, null] })] }) });

test("a recording starts only into the slot that was seen: still empty, or still holding the same clip", () => {
  const [empty, held, other] = [holding(), holding(clip({ id: 50 })), holding(clip({ id: 51 }))];
  const start: Aim = { op: "record_start", slot: { track: { id: 10 }, scene: { id: 1 } } };
  expect(objection(start, empty, empty)).toBeNull();
  expect(objection(start, held, held)).toBeNull();
  expect(objection(start, empty, held)).toContain("もう空ではない");
  expect(objection(start, held, other)).toContain("もう空ではない");
  expect(objection(start, held, empty)).toContain("重ねるクリップが、もうありません");
  expect(objection({ ...start, slot: { track: 1, scene: 1 } }, held, held)).not.toBeNull();
});
