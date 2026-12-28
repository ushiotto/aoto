// ノートのドラッグが、離す以外の終わり方をしたとき: ノートは元に戻り、何も送らず、ポインターも放す。
// どの終わり方も、掴むフック (src/hooks/usePointerHold.ts) 1 つが受け持つ。
import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi, type Mock } from "vitest";
import { commandsOf, type Action } from "../logic/action";
import { clip, note, project, track, view } from "./fixtures";
import { releasePointerCapture } from "./pointerCapture";
import { StillRoll } from "./StillRoll";

const ROLL = view({
  project: project({ tracks: [track({ clips: [clip({ name: "Riff", notes: [note({ pitch: 50 })] }), null] })] }),
});
const HOME = /^D2 1 拍目のノート。/u;
const VELOCITY = "D2 1 拍目のノートの強さ";
const POINTER = 7;

const theNote = () => screen.getByRole("button", { name: /拍目のノート。/u });
const theEdge = () => {
  const edge = theNote().querySelector(".note-edge");
  if (edge === null) throw new Error("ノートの右端が描かれていません");
  return edge;
};
const theBar = () => screen.getByRole("slider");

const GRIPS = [
  ["moving", theNote],
  ["resizing", theEdge],
  ["setting the velocity of", theBar],
] as const;
const ENDINGS = [
  ["the window goes to the back", () => fireEvent.blur(window)],
  ["the pointer is cancelled", (held: Element) => fireEvent.pointerCancel(held, { pointerId: POINTER })],
  ["the capture is lost", (held: Element) => fireEvent.lostPointerCapture(held, { pointerId: POINTER })],
] as const;
const CASES = GRIPS.flatMap(([doing, grip]) => ENDINGS.map(([what, end]) => ({ doing, grip, what, end })));

/** ノートの置き場所・長さ・強さ (画面に出ている姿)。 */
const shape = () => [theNote().getAttribute("style"), theBar().getAttribute("aria-valuenow")];

/** 送ったもの。 */
const sentBy = (run: Mock<(action: Action) => void>) =>
  run.mock.calls.flatMap(([action]) => commandsOf(action, ROLL.project));

/** ノートを掴んで動かしたところ。 */
function dragging(grip: () => Element) {
  const run = vi.fn<(action: Action) => void>();
  render(<StillRoll view={ROLL} selected={{ track: 10, scene: 1 }} run={run} />);
  const home = shape();
  const held = grip();
  fireEvent.pointerDown(held, { button: 0, pointerId: POINTER, clientX: 25, clientY: 100 });
  fireEvent.pointerMove(held, { pointerId: POINTER, clientX: 105, clientY: 20 });
  expect(shape()).not.toEqual(home);
  return { run, home, held };
}

beforeEach(() => {
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 320, 192));
});

test.each(CASES)("when $what while $doing a note, it goes back and nothing is sent", ({ grip, end }) => {
  const { run, home, held } = dragging(grip);
  end(held);
  expect(shape()).toEqual(home);
  expect(screen.getByRole("button", { name: HOME }).className).toBe("note chosen");
  expect(screen.getByRole("slider", { name: VELOCITY }).className).toBe("velocity chosen");
  expect(releasePointerCapture).toHaveBeenCalledExactlyOnceWith(POINTER);

  // 戻ってきたあとに動かしても・離しても、終わったドラッグは続かない。
  fireEvent.pointerMove(held, { pointerId: POINTER, clientX: 185, clientY: 60 });
  expect(shape()).toEqual(home);
  fireEvent.pointerUp(held, { pointerId: POINTER, clientX: 185, clientY: 60 });
  expect(run).not.toHaveBeenCalled();
});

test("another pointer being cancelled does not end the drag", () => {
  const { run, home, held } = dragging(theNote);
  fireEvent.pointerCancel(held, { pointerId: 9 });
  fireEvent.lostPointerCapture(held, { pointerId: 9 });
  expect(shape()).not.toEqual(home);
  fireEvent.pointerUp(held, { pointerId: POINTER, clientX: 105, clientY: 20 });
  expect(sentBy(run)).toMatchObject([{ type: "note_move" }]);
});

test("the right edge of a note, which lies inside the note, sends one command when it is let go", () => {
  const { run, held } = dragging(theEdge);
  fireEvent.pointerUp(held, { pointerId: POINTER, clientX: 105, clientY: 20 });
  expect(sentBy(run)).toMatchObject([{ type: "note_set_length" }]);
});

test("the window going to the back without a drag changes nothing", () => {
  const run = vi.fn<(action: Action) => void>();
  render(<StillRoll view={ROLL} selected={{ track: 10, scene: 1 }} run={run} />);
  const home = shape();
  fireEvent.blur(window);
  expect(shape()).toEqual(home);
  expect(releasePointerCapture).not.toHaveBeenCalled();
  expect(run).not.toHaveBeenCalled();
});
