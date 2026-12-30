// MIDI ファイル: 空のスロットに、ファイルのトラックを 1 つ選んで置く。書き出すほうは appMidiExport.test.tsx。
import { act, fireEvent, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import * as api from "../api";
import { answering, external, live, NEXT_DOC, seen } from "./appHarness";
import { carryFiles, carryTo, settled } from "./fileCarry";
import { clip, project } from "./fixtures";
import {
  AT,
  BASS,
  begin,
  button,
  closed,
  dialog,
  drop,
  escape,
  LEAD,
  news,
  PATH,
  press,
  said,
  sent,
  SONG,
  VOICE,
} from "./midiFileHarness";
import { marks, slot } from "./moveHarness";
import { summaryOf } from "./summary";

vi.mock(import("../api"));

beforeEach(begin);

test("a file dropped on an empty slot is read, and the first track that has notes to place is chosen", async () => {
  await drop("Lead シーン1");
  expect(sent("midi_read")).toEqual([{ op: "midi_read", path: PATH }]);
  expect(dialog().getByText("break.mid")).toBeDefined();
  expect(dialog().getByText(/174.00 BPM、4\/4。プロジェクトのテンポと拍子は変えません/u)).toBeDefined();
  const rows = within(dialog().getByRole("list", { name: "ファイルのトラック" })).getAllByRole("button");
  expect(rows.map((row) => row.getAttribute("aria-pressed"))).toEqual(["false", "true", "false"]);
  expect(dialog().getByText("ピッチベンドは入らない")).toBeDefined();
  expect(sent("midi_import")).toEqual([]);
});

test("placing sends one request, closes the dialog and says what did not fit until it is put away", async () => {
  await drop("Lead シーン1");
  await press("置く");
  const order = { path: PATH, from: 2, ...AT };
  expect(sent("midi_import")).toEqual([{ op: "midi_import", order, ...seen(0) }]);
  expect(closed()).toBe(true);
  expect(document.body.textContent).toContain(live(`midi-import --from=2 ${PATH} id:11 id:1`));
  expect(news()).toContain("12 ノートを置きました");
  expect(news()).toContain("1 個は、クリップの終わりで切れる");
  await press("MIDI ファイルの結果を片づける");
  expect(news()).toBeNull();
});

test("one channel of a track can be chosen, and another track starts with all of them", async () => {
  await drop("Lead シーン1");
  expect(dialog().queryByRole("combobox", { name: "チャンネル" })).toBeNull();
  await press(/Drums/u);
  fireEvent.change(dialog().getByRole("combobox", { name: "チャンネル" }), { target: { value: "10" } });
  await press("置く");
  expect(sent("midi_import")).toMatchObject([{ order: { from: 3, channel: 10 } }]);
  await drop("Lead シーン2");
  await press(/Drums/u);
  fireEvent.change(dialog().getByRole("combobox", { name: "チャンネル" }), { target: { value: "10" } });
  await press(/^2 ?Bass/u);
  await press("置く");
  expect(sent("midi_import")[1]).toMatchObject({ order: { from: 2, track: { id: 11 }, scene: { id: 2 } } });
  expect(sent("midi_import")[1]).not.toHaveProperty("order.channel");
});

test("a track without notes to place, and a slot filled meanwhile, say why and send nothing", async () => {
  await drop("Lead シーン1");
  await press(/Late/u);
  expect(dialog().getByText("このトラックには、置けるノートがありません")).toBeDefined();
  await press("置く");
  fireEvent.click(dialog().getByRole("button", { name: /Bass/u }));
  act(() => {
    external(
      { project: project({ tracks: [BASS, { ...LEAD, clips: [summaryOf(clip({ id: 70 })), null] }, VOICE] }) },
      { op: "show" },
    );
  });
  expect(dialog().getByText("このスロットは、もう空ではありません")).toBeDefined();
  await press("置く");
  expect(sent("midi_import")).toEqual([]);
});

test("a file that cannot be read says so in the dialog, and Escape sends nothing more", async () => {
  answering({ kind: "rejected", message: "not a MIDI file" });
  await drop("Lead シーン1");
  expect(dialog().getByRole("alert").textContent).toContain("not a MIDI file");
  await press("置く");
  escape();
  expect(closed()).toBe(true);
  expect(sent("midi_import")).toEqual([]);
});

test("a refused import keeps the dialog and the choice", async () => {
  await drop("Lead シーン1");
  await press(/Drums/u);
  answering({ kind: "rejected", message: "too many notes" });
  await press("置く");
  expect(dialog().getByRole("alert").textContent).toContain("too many notes");
  expect(button(/Drums/u).getAttribute("aria-pressed")).toBe("true");
});

test("two presses in a row place it once", async () => {
  await drop("Lead シーン1");
  const place = button("置く");
  fireEvent.click(place);
  fireEvent.click(place);
  await settled();
  expect(sent("midi_import")).toHaveLength(1);
});

test("a MIDI file is refused on a clip, on an audio track, beside the slots and beside another file", async () => {
  await drop("Bass シーン1");
  expect(said()).toContain("MIDI ファイルは、ノートのトラックの空のスロットに落とします");
  await drop("Voice シーン1");
  carryFiles([PATH], null)();
  await settled();
  await drop("Lead シーン1", [PATH, "/tmp/b.mid"]);
  expect(said()).toContain("MIDI ファイルは、1 つずつ落とします");
  expect(closed()).toBe(true);
  expect([...sent("midi_read"), ...sent("asset_import"), ...sent("assets_import")]).toEqual([]);
  carryTo("Lead シーン1", [PATH]);
  expect(marks("Lead シーン1")).toEqual(["landing"]);
});

test("the empty slot that is open offers to choose a file; giving up the choice does nothing", async () => {
  vi.mocked(api.pickMidiFile).mockResolvedValueOnce(null);
  await drop("Lead シーン1");
  escape();
  await press("MIDI ファイル…");
  expect(closed()).toBe(true);
  await press("MIDI ファイル…");
  expect(dialog().getByText("break.mid")).toBeDefined();
  expect(slot("Lead シーン1")).toBeDefined();
});

test("a file chosen while another document came in opens nothing, and the bar says why", async () => {
  await drop("Lead シーン1");
  escape();
  vi.mocked(api.pickMidiFile).mockImplementationOnce(() => {
    external({ document: NEXT_DOC, project: SONG }, { op: "new" });
    return Promise.resolve(PATH);
  });
  await press("MIDI ファイル…");
  expect(closed()).toBe(true);
  expect(said()).toContain("別の文書に替わりました");
  expect(sent("midi_read")).toHaveLength(1);
});

test("the answer about a file that was given up says nothing about the next one", async () => {
  const late: ((outcome: Awaited<ReturnType<typeof api.execute>>) => void)[] = [];
  vi.mocked(api.execute).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        late.push(resolve);
      }),
  );
  await drop("Lead シーン1", ["/tmp/slow.mid"]);
  expect(dialog().getByText("読んでいます…")).toBeDefined();
  escape();
  await drop("Lead シーン1");
  late[0]?.({ ok: false, refusal: { kind: "rejected", message: "slow.mid is broken" } });
  await settled();
  expect(dialog().queryByRole("alert")).toBeNull();
  expect(dialog().getByText("break.mid")).toBeDefined();
  expect(button(/^2 ?Bass/u).getAttribute("aria-pressed")).toBe("true");
});

test("the news of a file stays with its document", async () => {
  await drop("Lead シーン1");
  await press("置く");
  expect(news()).not.toBeNull();
  act(() => {
    external({ document: NEXT_DOC, project: SONG }, { op: "new" });
  });
  expect(news()).toBeNull();
});

test("another document closes the dialog", async () => {
  await drop("Lead シーン1");
  act(() => {
    external({ document: NEXT_DOC, project: SONG }, { op: "new" });
  });
  expect(closed()).toBe(true);
  expect(news()).toBeNull();
});
