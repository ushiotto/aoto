import { expect, test } from "vitest";
import { project, track, view } from "../test/fixtures";
import { SONG } from "../test/foundCarry";
import { drumTrack, padOn } from "../test/padFixture";
import { filesArrival, filesAt, liveFiles, type FileHold } from "./fileDrop";

const SEEN = view({ project: SONG });
const AT = { point: { x: 1, y: 1 }, copying: false };
const [SCENE] = SONG.scenes.map(({ id }) => id);
const holding = (over: Partial<FileHold> = {}, paths = ["/tmp/a/Snare.wav"]): FileHold => ({
  ...filesAt(paths, SEEN.document, { ...AT, over: null }),
  ...over,
});
const slot = (id: number) => ({ over: { track: id, scene: SCENE ?? 0 } });

/** 断る言葉。 */
const words = (hold: FileHold, busy = false) => {
  const arrival = filesArrival(SEEN, hold, busy);
  expect(arrival?.target).toBeNull();
  return arrival?.words;
};

test("nothing over the window, nothing to say", () => {
  expect(filesArrival(SEEN, null, false)).toBeNull();
});

test("a file goes where a found sound would go, and is only taken in anywhere else", () => {
  const into = (hold: FileHold) => filesArrival(SEEN, hold, false)?.target?.into;
  expect(into(holding(slot(12)))).toEqual({ type: "slot", track: { id: 12 }, scene: { id: SCENE } });
  expect(into(holding(slot(10)))).toEqual({ type: "sampler", track: { id: 10 } });
  const elsewhere = filesArrival(SEEN, holding(), false);
  expect(elsewhere?.target).toMatchObject({ what: "project" });
  expect(elsewhere?.target?.into).toBeUndefined();
  expect(elsewhere?.words).toContain("「Snare.wav」を取り込み");
});

test("a pad takes the file, an empty place becomes a new pad", () => {
  const kit = view({ project: project({ tracks: [drumTrack([padOn(20, 36, null)])] }) });
  const into = (note: number, pad: number | null) =>
    filesArrival(kit, holding({ pad: { track: 10, note, pad } }), false)?.target?.into?.type;
  expect([into(36, 20), into(37, null)]).toEqual(["pad", "new_pad"]);
});

test("what cannot be taken is refused with its reason", () => {
  expect(words(holding({}, ["/a.wav", "/b.wav"]))).toContain("1 つです (いま 2 個)");
  expect(words(holding({}, []))).toContain("いま 0 個");
  expect(words(holding(slot(11)))).toContain("ここには置けません");
  expect(words(holding(), true)).toContain("前の取り込みが終わるのを待っています");
});

test("a file is let go with the document or with what was under it", () => {
  const hold = holding(slot(12));
  expect(liveFiles(hold, SEEN)).toBe(hold);
  expect(liveFiles(hold, { ...SEEN, document: "00000000000000ff" })).toBeNull();
  expect(liveFiles(hold, view({ project: project({ tracks: [track({ id: 1 })] }) }))).toBeNull();
});

test("a MIDI file goes only to an empty slot for notes, and says that a track is chosen next", () => {
  const blank = track({ id: 14, name: "Lead", clips: [null] });
  const song = view({ project: project({ tracks: [...SEEN.project.tracks, blank] }) });
  const arrive = (hold: FileHold, busy = false) => filesArrival(song, { ...hold, paths: ["/tmp/a.MID"] }, busy);
  expect(arrive(holding(slot(14)))).toMatchObject({
    target: { what: "midi" },
    label: "＋ a.MID",
    words: "「a.MID」のトラックを選んで、Lead › シーン 1 に置く",
  });
  const refused = [arrive(holding(slot(12))), arrive(holding()), arrive(holding(slot(14)), true)];
  expect(refused.map((arrival) => arrival?.target)).toEqual([null, null, null]);
  expect(refused[2]?.words).toContain("前の仕事が終わるのを待っています");
});
