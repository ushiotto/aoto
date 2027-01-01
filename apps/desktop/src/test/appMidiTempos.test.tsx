// MIDI ファイルの途中のテンポの変化を、曲に置くかを、置くダイアログで選ぶ。言うことの数え方は fileTempos.test.ts。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { MidiTempos } from "../types";
import { external, live, seen } from "./appHarness";
import {
  answer,
  AT,
  begin,
  dialog,
  drop,
  escape,
  LISTING,
  news,
  PATH,
  PLACED,
  press,
  sent,
  SONG,
} from "./midiFileHarness";
import { playhead } from "./transportFixtures";

vi.mock(import("../api"));

const CHANGES: MidiTempos = { first: 174, written: true, changes: 2, merged: 0, beats: 8 };
const listing = (changes: MidiTempos) => ({ ...LISTING, tempos: 3, changes });

beforeEach(async () => {
  await begin();
  answer({ midi_listing: listing(CHANGES) });
});

const field = () => dialog().getByRole<HTMLSelectElement>("combobox", { name: "途中のテンポの変化" });
const choose = (value: string) => {
  fireEvent.change(field(), { target: { value } });
};
const notes = () =>
  within(dialog().getByRole("list", { name: "テンポを置くと" }))
    .getAllByRole("listitem")
    .map((own) => own.textContent);
const at = (beats: number) => {
  act(() => {
    external({ project: SONG, playhead: playhead({ beats }) }, { op: "show" });
  });
};

test("the tempos are left out until they are asked for", async () => {
  await drop("Lead シーン1");
  expect(field().value).toBe("out");
  expect(screen.queryByRole("list", { name: "テンポを置くと" })).toBeNull();
  await press("置く");
  expect(sent("midi_import")).toEqual([{ op: "midi_import", order: { path: PATH, from: 2, ...AT }, ...seen(0) }]);
});

test("from the start of the song: what changes is told first, and the line of the CLI says the same", async () => {
  await drop("Lead シーン1");
  choose("start");
  expect(notes()[0]).toBe("1 小節めで、いまの 120 BPM が 174 BPM になります");
  expect(dialog().getByText(/プロジェクトの拍子は変えません/u)).toBeDefined();
  const tempos = { at: 0, first: 174, placed: 2, merged: 0, replaced: 0 };
  answer({ midi_listing: listing(CHANGES), midi_placed: { ...PLACED, tempos } });
  await press("置く");
  expect(sent("midi_import")).toMatchObject([{ order: { from: 2, tempos_at: 0 } }]);
  expect(document.body.textContent).toContain(live(`midi-import --from=2 --tempos-at=0 ${PATH} id:11 id:1`));
  expect(news()).toContain("テンポを 174 BPM にして、そのあとに変化を 2 個置いた");
  expect(news()).not.toContain("入れていない");
});

test("the bar of the playhead is the one at the moment of the choice", async () => {
  at(9.5);
  await drop("Lead シーン1");
  choose("bar");
  expect(field().selectedOptions[0]?.textContent).toBe("3 小節めから");
  at(21);
  expect(field().selectedOptions[0]?.textContent).toBe("3 小節めから");
  expect(notes()[0]).toContain("3 小節めで");
  await press("置く");
  expect(sent("midi_import")).toMatchObject([{ order: { tempos_at: 8 } }]);
});

test("another file starts without them again", async () => {
  await drop("Lead シーン1");
  choose("start");
  escape();
  await drop("Lead シーン2");
  expect(field().value).toBe("out");
});

test("tempos that cannot be placed say why, and the notes still can", async () => {
  const refused = { name: "too_many_midi_tempos" as const, of: { found: 1200, others: 0 } };
  answer({ midi_listing: listing({ ...CHANGES, refused }) });
  await drop("Lead シーン1");
  expect(field().disabled).toBe(true);
  expect(dialog().getByText(/ファイルのテンポの変化 1200 個/u)).toBeDefined();
  await press("置く");
  expect(sent("midi_import")).toHaveLength(1);
  expect(sent("midi_import")[0]).not.toHaveProperty("order.tempos_at");
});

test("a file with one tempo offers no choice", async () => {
  answer();
  await drop("Lead シーン1");
  expect(dialog().queryByRole("combobox", { name: "途中のテンポの変化" })).toBeNull();
});
