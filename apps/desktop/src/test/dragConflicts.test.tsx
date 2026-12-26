// レビュー (#116): ドラッグに、ほかのことが重なったとき。2 本めのポインター、開いている欄と Escape、ダイアログ、
// 離した直後に届くキャプチャの喪失。どれでも、始めたドラッグだけが、多くても 1 度だけ送る。
import { act, fireEvent, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { askToClose, external, renderApp, requests, sent, serve } from "./appHarness";
import { dial, down, handleOf, move, openChain, panel, press, settled, spoken, turnsSent, up } from "./chainHarness";
import { clip, note, project, track, view } from "./fixtures";
import { hasPointerCapture, setPointerCapture } from "./pointerCapture";

vi.mock(import("../api"));

const lose = (element: Element) => fireEvent.lostPointerCapture(element, { pointerId: 5 });
const settings = () => screen.queryByRole("region", { name: "メトロノームの設定" });
/** 2 本めのポインター。 */
const SECOND = { button: 0, pointerId: 9 };
const DRIVE = "Bass 7 Saturator Drive";

beforeEach(() => {
  setPointerCapture.mockClear();
});

const theNote = () => screen.getByRole("button", { name: /拍目のノート。/u });
const start = () => theNote().getAttribute("aria-label")?.split(" 拍目")[0];

/** クリップを開き、ノート (D2、1 拍目) を掴んで 1.5 拍目へ動かしたところ。開いたときの依頼は、数えない。 */
async function grabNote(prepare: () => void = () => {}) {
  serve(
    view({ project: project({ tracks: [track({ clips: [clip({ notes: [note({ id: 100, pitch: 50 })] }), null] })] }) }),
  );
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass シーン1 Clip 1" }));
  await screen.findByRole("button", { name: /拍目のノート。/u });
  // スロットを押したときのもの (クリップも運べるので、つかむ) は、数えない。
  setPointerCapture.mockClear();
  prepare();
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
  down(theNote(), 25, 100);
  move(theNote(), 65, 100);
  expect(start()).toBe("D2 1.5");
  const before = requests().length;
  return { user, since: () => requests().slice(before) };
}

test("a second pointer on the note that is being dragged is refused: the first one still moves it", async () => {
  const { since } = await grabNote();
  fireEvent.pointerDown(theNote(), { ...SECOND, clientX: 65, clientY: 100 });
  fireEvent.pointerUp(theNote(), { ...SECOND, clientX: 65, clientY: 100 });
  expect(since()).toEqual([]);
  expect(start()).toBe("D2 1.5");
  up(theNote(), 65, 100);
  expect(since()).toMatchObject([{ command: { type: "note_move", note: { id: 100 }, start: 1.5 } }]);
  expect(setPointerCapture).toHaveBeenCalledExactlyOnceWith(5);
});

test("a hold whose capture is gone does not block the next drag", async () => {
  const { since } = await grabNote();
  // 掴んだ要素が消えると、ブラウザは、だれにも知らせずにキャプチャを捨てる。
  hasPointerCapture.mockReturnValueOnce(false);
  fireEvent.pointerDown(theNote(), { ...SECOND, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(theNote(), { ...SECOND, clientX: 105, clientY: 100 });
  fireEvent.pointerUp(theNote(), { ...SECOND, clientX: 105, clientY: 100 });
  expect(since()).toMatchObject([{ command: { type: "note_move" } }]);
});

/** 並べ替えのつまみ。見出しの高さ 20 px が並んでいることにする。 */
function gripOf(name: string) {
  for (const [at, item] of panel().getAllByRole("listitem").entries()) {
    vi.spyOn(item, "getBoundingClientRect").mockReturnValue(new DOMRect(0, at * 20, 300, 20));
  }
  return panel().getByRole("button", { name: `${name} を並べ替える` });
}

/** EQ を掴んで、2 番めの前まで動かしたところ。 */
async function grabDevice() {
  await openChain();
  const grip = gripOf("Bass 6 EQ");
  down(grip, 0, 110);
  move(grip, 0, 25);
  return grip;
}

test("a second pointer on a grip is refused, whichever device it is, and its cancel does not end the reorder", async () => {
  const grip = await grabDevice();
  for (const other of [grip, gripOf("Bass 5 Gain")]) {
    fireEvent.pointerDown(other, { ...SECOND, clientY: 90 });
    fireEvent.pointerCancel(other, SECOND);
  }
  up(grip, 0, 25);
  expect(requests()).toHaveLength(1);
  expect(sent()).toMatchObject({ type: "device_move", device: { id: 1006 }, position: 2 });
});

test("a second pointer on a dial is refused: the first one still turns it", async () => {
  await openChain();
  press("Bass 7 Saturator");
  const target = dial(DRIVE);
  down(target, 100);
  fireEvent.pointerDown(target, { ...SECOND, clientX: 100 });
  fireEvent.pointerUp(target, { ...SECOND, clientX: 100 });
  move(target, 110);
  up(target, 110);
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["sat_drive_db=2.4"]);
});

test("the capture that is lost right after a normal end changes nothing", async () => {
  const { handle } = await handleOf("Bell 1");
  down(handle, 140, 60);
  move(handle, 240, 36);
  up(handle, 240, 36);
  lose(handle);
  up(handle, 200, 36);
  await settled();
  expect(turnsSent().map((turn) => turn.values)).toEqual(["eq_bell1_hz=5000 eq_bell1_db=12"]);
  expect(spoken("Bass 6 EQ Bell 1 gain")).toBe("12 dB");

  const grip = gripOf("Bass 6 EQ");
  down(grip, 0, 110);
  move(grip, 0, 25);
  up(grip, 0, 25);
  lose(grip);
  up(grip, 0, 45);
  await settled();
  expect(requests().filter((request) => request.op === "dispatch")).toHaveLength(1);
});

test.each([
  ["a note", async () => (await grabNote(), theNote())],
  ["a device", grabDevice],
] as const)("a release that comes after a dialog appeared over the drag of %s sends nothing", async (_what, grab) => {
  const held = await grab();
  const before = requests().length;
  act(() => {
    external({ dirty: true }, { op: "show" });
  });
  askToClose();
  await screen.findByRole("alertdialog", { name: "保存していない変更があります" });
  expect(document.querySelector(".dragging")).toBeNull();
  up(held, 65, 45);
  await settled();
  expect(requests()).toHaveLength(before);
});

test("Escape cancels the drag first, even with the focus inside an open panel; the next Escape closes the panel", async () => {
  const { user, since } = await grabNote(() => {
    fireEvent.click(screen.getByRole("button", { name: "メトロノームの設定" }));
  });
  screen.getByRole("button", { name: "カウントインの小節数を上げる" }).focus();
  await user.keyboard("{Escape}");
  expect(start()).toBe("D2 1");
  expect(settings()).not.toBeNull();
  up(theNote(), 65, 100);
  expect(since()).toEqual([]);

  await user.keyboard("{Escape}");
  expect(settings()).toBeNull();
});
