// オーディオクリップの操作が当てにしているもの: 見ていたクリップが、見ていた音声ファイルの同じ中身を鳴らしている。
import { expect, test } from "vitest";
import { audioClip, BREAK, loops } from "../test/clipFixtures";
import { clip, note, project, track, view } from "../test/fixtures";
import type { Asset, Project } from "../types";
import type { ScreenCommand } from "./action";
import { checkedRequest } from "./premise";

const SEEN = project({ tracks: [loops([audioClip({ id: 51 }), null])], assets: [BREAK] });
const sent = (now: Project, command: ScreenCommand) =>
  checkedRequest([command], view({ project: SEEN }), view({ project: now, revision: 7 })) !== null;

const at = { track: { id: 90 }, scene: { clip: 51 } };
const EDITS: ScreenCommand[] = [
  { type: "clip_set_region", ...at, start: 1, end: 2 },
  { type: "clip_set_start", ...at, frame: 1 },
  { type: "clip_set_loop", ...at, start: 1, end: 2 },
  { type: "clip_set_loop_enabled", ...at, enabled: true },
  { type: "clip_set_sound", ...at, param: "gain_db", value: 0 },
];
const PLACE: ScreenCommand = {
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
