// 重ねて録っているあいだ、弾き終えたノートが、開いているピアノロールに出る。選べず、終えたら消える。
import { act, fireEvent } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import type { NewNote, OverdubChange } from "../types";
import { external, renderApp, requests, serve } from "./appHarness";
import { app } from "./appRole";
import { settled } from "./chainHarness";
import { clip, project, track, view } from "./fixtures";
import { noteRecording } from "./recordingScene";
import { button } from "./screenSteps";

vi.mock(import("../api"));

const note = (pitch: number, start: number): NewNote => ({ pitch, start, length: 0.5, velocity: 90 });
const tell = (number: number, notes: NewNote[], change: Partial<OverdubChange> = {}) => {
  act(() => {
    vi.mocked(api.onOverdubChanged).mock.lastCall?.[0]({
      document: app.current.document,
      take: "notes-1",
      clip: 50,
      number,
      whole: number === 1,
      notes,
      ...change,
    });
  });
};
const drawn = () => [...document.querySelectorAll<HTMLElement>(".note.overdubbed")];

const recording = async () => {
  const stage = project({ tracks: [track({ clips: [clip({ id: 50, name: "Riff" }), null] })] });
  serve(view({ project: stage }));
  await renderApp();
  fireEvent.click(await button("Bass シーン1 Riff"), { detail: 1 });
  await settled();
  app.current = { ...app.current, note_recording: noteRecording({ track: 10, scene: 1, over: true }) };
  act(() => {
    external({}, { op: "record_stop" });
  });
  await settled();
};

test("届いたノートが足され、終えたら消える", async () => {
  await recording();
  expect(drawn()).toHaveLength(0);
  tell(1, [note(48, 0)]);
  const [first] = drawn();
  tell(2, [note(50, 1)]);
  expect(drawn()).toHaveLength(2);
  expect(drawn()[0]).toBe(first);
  const { note_recording: _, ...rest } = app.current;
  app.current = rest;
  act(() => {
    external({}, { op: "record_stop" });
  });
  await settled();
  expect(drawn()).toHaveLength(0);
});

test("弾き終えたノートは、ノートとして選べず、読み上げず、押しても何も頼まない", async () => {
  await recording();
  tell(1, [note(48, 0)]);
  const before = requests().length;
  expect(drawn().map((own) => own.getAttribute("aria-hidden"))).toEqual(["true"]);
  for (const own of drawn()) fireEvent.click(own);
  await settled();
  expect(requests()).toHaveLength(before);
});

test("取りこぼしたら、全体を頼む", async () => {
  await recording();
  tell(1, [note(48, 0)]);
  vi.mocked(api.wantPerformance).mockClear();
  tell(3, [note(50, 1)]);
  expect(api.wantPerformance).toHaveBeenCalledTimes(1);
  expect(drawn()).toHaveLength(1);
});
