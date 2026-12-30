// ピアノロールの、空いたところからの囲み。触れたノートを選ぶ。DOM に依存しない。
import type { ClipId, Note } from "../types";
import { choiceOf, type NoteChoice } from "./noteChoice";
import { DRAG_THRESHOLD, GRID_HEIGHT, highestOf, isVisible, ROW_HEIGHT } from "./rollMath";

/** 欄の、画面の中での場所 (`getBoundingClientRect`)。 */
type Box = Pick<DOMRect, "left" | "top" | "width">;

interface Point {
  x: number;
  y: number;
}
/** 囲んでいるあいだに変わらないはずのもの。変わったら、同じポインターの位置が別のノートを指すので、囲みは終わる。 */
export interface FrameArea {
  clip: ClipId;
  clipBeats: number;
  lowest: number;
}
/** 途中の囲み。位置は、グリッドの左上から (px)。 */
export interface NoteFrame extends FrameArea {
  from: Point;
  to: Point;
  width: number;
  /** 囲んだものを足す、もとの選択 (Shift)。無ければ、選び直す。 */
  base: NoteChoice | null;
  /** Shift を押して始めた。 */
  adds: boolean;
  /** しきい値を超えて動いたか (超えなければクリック扱い)。 */
  moved: boolean;
}

/** `client` を、欄の中の位置にする。外なら、縁。 */
const within = (client: Point, box: Box): Point => ({
  x: Math.max(0, Math.min(box.width, client.x - box.left)),
  y: Math.max(0, Math.min(GRID_HEIGHT, client.y - box.top)),
});

/** 空いたところを押した。 */
export function startFrame(
  area: FrameArea,
  client: Point,
  box: Box,
  held: { choice: NoteChoice | null; adds: boolean },
): NoteFrame {
  const from = within(client, box);
  const base = held.adds ? held.choice : null;
  return { ...area, from, to: from, width: box.width, base, adds: held.adds, moved: false };
}

export function pullFrame(frame: NoteFrame, client: Point, box: Box): NoteFrame {
  const to = within(client, box);
  const moved = frame.moved || Math.hypot(to.x - frame.from.x, to.y - frame.from.y) >= DRAG_THRESHOLD;
  return moved ? { ...frame, to, moved } : frame;
}

/** 囲みが、まだ同じ絵の上にあるか。違えば null。 */
export const liveFrame = (frame: NoteFrame, { clip, clipBeats, lowest }: FrameArea): NoteFrame | null =>
  frame.clip === clip && frame.clipBeats === clipBeats && frame.lowest === lowest ? frame : null;

/** 囲みの置き場所 (描くとき)。 */
export function frameBox({ from, to, width }: NoteFrame) {
  return {
    left: `${(Math.min(from.x, to.x) / width) * 100}%`,
    width: `${(Math.abs(to.x - from.x) / width) * 100}%`,
    top: Math.min(from.y, to.y),
    height: Math.abs(to.y - from.y),
  };
}

/** 囲みに触れたノート (見えているものだけ) と、Shift で始めたなら、もとの選択。 */
export function framed(frame: NoteFrame, notes: readonly Note[]): NoteChoice | null {
  const { from, to, width, clipBeats, lowest, base, clip } = frame;
  const [left, right] = [from.x, to.x].map((x) => (x / width) * clipBeats).toSorted((a, b) => a - b);
  const [top, bottom] = [from.y, to.y].toSorted((a, b) => a - b);
  if (left === undefined || right === undefined || top === undefined || bottom === undefined) return base;
  const touched = notes.filter((note) => {
    const row = (highestOf(lowest) - note.pitch) * ROW_HEIGHT;
    return (
      isVisible(note.pitch, lowest) &&
      note.start <= right &&
      note.start + note.length > left &&
      row <= bottom &&
      row + ROW_HEIGHT > top
    );
  });
  return choiceOf(clip, [...(base?.notes ?? []), ...touched.map(({ id }) => id)]);
}
