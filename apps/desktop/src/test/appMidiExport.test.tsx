// MIDI ファイルに書き出す: 音を書き出すダイアログから、開いているクリップと曲のノートを。
import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, external, NEXT_DOC } from "./appHarness";
import { settled } from "./fileCarry";
import { begin, closed, dialog, news, press, sent, SONG } from "./midiFileHarness";
import { slot } from "./moveHarness";

vi.mock(import("../api"));

beforeEach(begin);

test("a place for the export chosen while another document came in writes nothing", async () => {
  await press("音を書き出す");
  vi.mocked(api.pickMidiFileToSave).mockImplementationOnce(() => {
    external({ document: NEXT_DOC, project: SONG }, { op: "new" });
    return Promise.resolve("/tmp/out.mid");
  });
  await press("曲のノート…");
  expect(sent("midi_export")).toEqual([]);
});

test("the open clip and the song are written where the person says, and the bar tells what was left out", async () => {
  fireEvent.click(slot("Bass シーン1"));
  await settled();
  await press("音を書き出す");
  await press("開いているクリップのノート…");
  expect(api.pickMidiFileToSave).toHaveBeenLastCalledWith("Riff.mid");
  const what = { type: "clip", track: { id: 10 }, scene: { clip: 50 } };
  expect(sent("midi_export")).toEqual([{ op: "midi_export", order: { out: "/tmp/out.mid", what } }]);
  expect(closed()).toBe(true);
  expect(news()).toContain("out.mid を書き出しました · 1 トラック · 12 ノート");
  expect(news()).toContain("オーディオのクリップ 2 個は書いていない");
  await press("音を書き出す");
  await press("曲のノート…");
  expect(sent("midi_export")[1]).toMatchObject({ order: { what: { type: "song" } } });
});

test("without an open clip of notes only the song is offered, and a refusal stays in the dialog", async () => {
  await press("音を書き出す");
  expect(screen.queryByRole("button", { name: "開いているクリップのノート…" })).toBeNull();
  answering({ kind: "rejected", message: "no notes to write" });
  await press("曲のノート…");
  expect(dialog().getByRole("alert").textContent).toContain("no notes to write");
  vi.mocked(api.pickMidiFileToSave).mockResolvedValueOnce(null);
  await press("曲のノート…");
  expect(sent("midi_export")).toHaveLength(1);
});
