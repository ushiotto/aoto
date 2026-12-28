// ノートを写すテストの土台: A と B を選んだところと、⌘ のキー。
import { fireEvent, screen } from "@testing-library/react";
import type { NewNote } from "../types";
import { down, up } from "./chainHarness";
import { note } from "./fixtures";
import { open, theNote } from "./noteHarness";
import { present } from "./present";

export const A = note({ id: 100, pitch: 45, start: 0, length: 0.5 });
export const B = note({ id: 101, pitch: 47, start: 0.5, length: 0.25 });
export const AT = { track: { id: 10 }, scene: { clip: 50 } };
export const ids = (...named: number[]) => named.map((id) => ({ id }));
export const roll = () => present(document.querySelector(".roll"));
/** ⌘ と一緒に押す。 */
export const press = (name: string, target: Element = roll()) =>
  fireEvent.keyDown(target, { key: name, metaKey: true });
export const chosen = () =>
  screen.getAllByRole("button", { name: /拍目のノート。/u }).map((own) => own.getAttribute("aria-pressed") === "true");
export const tap = (target: Element, more: object = {}) => {
  down(target, 100, 100, more);
  up(target, 100, 100);
};
export const values = (...notes: NewNote[]) =>
  notes.map(({ pitch, start, length, velocity }) => ({ pitch, start, length, velocity }));
/** A と B を、`by` 拍ずらしたもの。 */
export const after = (by: number) => values({ ...A, start: A.start + by }, { ...B, start: B.start + by });

/** A と B を選んだところ。 */
export async function choosing() {
  await open([A, B]);
  tap(theNote(0));
  tap(theNote(1), { shiftKey: true });
}
