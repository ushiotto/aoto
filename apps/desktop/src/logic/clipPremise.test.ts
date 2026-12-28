// オーディオクリップの操作が当てにしているもの: 見ていたクリップが、見ていた音声ファイルの同じ中身を鳴らしている。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { clip, note, project, track, transport, view } from "../test/fixtures";
import type { Clips } from "../test/summary";
import type { Asset, Project } from "../types";
import type { SentCommand } from "./action";
import { checkedRequest } from "./premise";

const SEEN = project({ tracks: [loops([audioClip({ id: 51 }), null])], assets: [BREAK] });
const sent = (now: Project, command: SentCommand) =>
  checkedRequest([command], view({ project: SEEN }), view({ project: now, revision: 7 })) !== null;

const at = { track: { id: 90 }, scene: { clip: 51 } };
const EDITS: SentCommand[] = [
  { type: "clip_set_region", ...at, start: 1, end: 2 },
  { type: "clip_set_start", ...at, frame: 1 },
  { type: "clip_set_loop", ...at, start: 1, end: 2 },
  { type: "clip_set_loop_enabled", ...at, enabled: true },
  { type: "clip_set_sound", ...at, param: "gain_db", value: 0 },
  { type: "clip_set_warp", ...at, enabled: true },
  { type: "clip_set_warp_bars", ...at, bars: 2 },
  { type: "warp_marker_add", ...at, frame: 1, beat: null },
];
const PLACE: SentCommand = {
  type: "clip_set_audio",
  track: { id: 90 },
  scene: { id: 2 },
  asset: { id: BREAK.id },
  name: null,
};

const other: Asset = { ...BREAK, id: 71 };
const swapped: Asset = { ...BREAK, source: { ...BREAK.source, content: { bytes: 1, sha256: "b" } } };
const song = (first: ReturnType<typeof audioClip> | null, assets: Asset[] = [BREAK]) =>
  project({ tracks: [loops([first, null])], assets });

test("an edit of an audio clip goes only to the clip and the sound that were seen", () => {
  const gone: [string, Project][] = [
    ["cleared", song(null)],
    ["another clip", song(audioClip({ id: 52 }))],
    ["another file", song(audioClip({ id: 51, asset: 71 }), [BREAK, other])],
    ["another content", song(audioClip({ id: 51 }), [swapped])],
    ["no file", song(audioClip({ id: 51 }), [])],
  ];
  for (const command of EDITS) {
    expect(sent(SEEN, command), command.type).toBe(true);
    for (const [name, now] of gone) expect(sent(now, command), `${command.type}: ${name}`).toBe(false);
  }
});

test("the bars are of the region and in the signature that were seen; other warp edits do not care", () => {
  const seen = audioClip({ id: 51 });
  const bars: SentCommand = { type: "clip_set_warp_bars", ...at, bars: 2 };
  const tempo: SentCommand = { type: "clip_set_warp_tempo", ...at, bpm: 174 };
  const regions = [
    { start: 1, end: 48_000 },
    { start: 0, end: 47_999 },
  ];
  const moved = regions.map((region) => song({ ...seen, audio: { ...seen.audio, region } }));
  const signatures = [
    { numerator: 3, denominator: 4 },
    { numerator: 4, denominator: 8 },
  ];
  const metered = signatures.map((signature) =>
    project({ tracks: SEEN.tracks, assets: [BREAK], transport: transport({ time_signature: signature }) }),
  );
  for (const now of [...moved, ...metered]) {
    expect(sent(now, bars)).toBe(false);
    expect(sent(now, tempo)).toBe(true);
  }
});

test("a sound is placed only in the slot and from the file that were seen", () => {
  expect(sent(SEEN, PLACE)).toBe(true);
  expect(sent(song(audioClip({ id: 51 }), [swapped]), PLACE)).toBe(false);
  const taken = project({ tracks: [loops([null, audioClip({ id: 52 })])], assets: [BREAK] });
  expect(sent(taken, PLACE)).toBe(false);
});

test("a note clip has no sound to edit", () => {
  const notes = project({ tracks: [track({ id: 90, clips: [clip({ id: 51, notes: [note()] }), null] })] });
  for (const edit of EDITS) {
    expect(checkedRequest([edit], view({ project: notes }), view({ project: notes })), edit.type).toBeNull();
  }
});

/** Bass (10) の Clip (50) を、Drums (11) の 2 つめのスロットへ。 */
const TO = { track: { id: 10 }, scene: { clip: 50 }, to_track: { id: 11 }, to_scene: { id: 2 } };
const bass = track({ clips: [clip({ id: 50 }), null] });
const drums = (clips: Clips = [null, null]) => project({ tracks: [bass, track({ id: 11, name: "Drums", clips })] });
const goes = (now: Project, command: SentCommand) =>
  checkedRequest([command], view({ project: drums() }), view({ project: now, revision: 7 })) !== null;

test.each(["clip_move", "clip_copy"] as const)("%s goes only into a slot that is still as it was seen", (type) => {
  expect(goes(drums(), { type, ...TO })).toBe(true);
  // 別のスロットが埋まっても、行き先は同じ。
  expect(goes(drums([clip({ id: 90 }), null]), { type, ...TO })).toBe(true);
  const gone: [string, Project][] = [
    ["filled", drums([null, clip({ id: 90 })])],
    ["no track", project({ tracks: [bass] })],
    ["no scene", { ...drums(), scenes: drums().scenes.slice(0, 1) }],
    ["no clip", project({ tracks: [track({ clips: [null, null] }), track({ id: 11, clips: [null, null] })] })],
  ];
  for (const [name, now] of gone) expect(goes(now, { type, ...TO }), name).toBe(false);
});

test("a duplicate goes wherever there is room: the app picks the slot", () => {
  const { track: at10, scene } = TO;
  const full = project({ tracks: [track({ clips: [clip({ id: 50 }), clip({ id: 90 })] })] });
  expect(goes(full, { type: "clip_duplicate", track: at10, scene })).toBe(true);
});
