import { expect, it } from "vitest";
import { clip, project, track, view } from "../test/fixtures";
import { midiPlacing } from "./midiPlace";

const AT = { track: 10, scene: 1 };
const CHOSEN = { from: 2, channel: null, tempos: null };
const blank = view({ project: project({ tracks: [track({ id: 10, clips: [null, null] })] }) });
const place = (now = blank) => midiPlacing("/tmp/a.mid", CHOSEN, AT, { seen: blank, now });

it("空のままなら、いまの表示を前提に、ID で指して送る", () => {
  const order = { path: "/tmp/a.mid", from: 2, track: { id: 10 }, scene: { id: 1 } };
  const now = { ...blank, revision: 7 };
  expect(place(now)).toEqual({
    request: { op: "midi_import", order, expected_document: blank.document, expected_revision: 7 },
  });
});

it("埋まったか、無くなったか、音のトラックか、別の文書なら、送らずにわけを言う", () => {
  const full = view({ project: project({ tracks: [track({ id: 10, clips: [clip(), null] })] }) });
  const gone = view({ project: project({ tracks: [] }) });
  const audio = view({ project: project({ tracks: [track({ id: 10, role: "audio", clips: [null, null] })] }) });
  const taken = { why: "そのスロットは、もう空ではないか、無くなっています。何もしていません" };
  expect([full, gone, audio].map((now) => place(now))).toEqual([taken, taken, taken]);
  expect(place({ ...blank, document: "00000000000000ff" })).toEqual({
    why: "別の文書に替わりました。何も送っていません",
  });
});
