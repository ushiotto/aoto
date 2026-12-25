import { useCallback, useEffect, useRef, useState, type PointerEvent } from "react";
import {
  dragCommand,
  liveDrag,
  startDrag,
  updateDrag,
  type ClipTarget,
  type Drag,
  type DragKind,
} from "../logic/rollDrag";
import type { Clip, NoteId } from "../types";
import type { Action } from "../logic/action";
import { useKeyTarget } from "./useKeyTarget";

type Pointer = PointerEvent<HTMLElement>;

export interface NoteDrag {
  /** ドラッグ中のノート。していなければ null。 */
  drag: Drag | null;
  /** ノート (またはその右端・強さの棒) の `onPointerDown` に渡す。ノートは ID で指す。 */
  begin: (kind: DragKind, note: NoteId) => (e: Pointer) => void;
  /** ドラッグを始められる要素すべてに広げて渡す。 */
  handlers: {
    onPointerMove: (e: Pointer) => void;
    onPointerUp: (e: Pointer) => void;
    onPointerCancel: () => void;
    onLostPointerCapture: () => void;
  };
}

/** ポインターをつかんでいる要素。 */
interface Capture {
  element: Element;
  pointerId: number;
}

/**
 * ピアノロールのノートのドラッグ。動かしている間は画面だけを変え、離したときに 1 コマンドだけ送る。
 *
 * つかんでいるのはノートの ID。ドラッグの途中でそのノートがなくなったら・動かされたら (CLI が消した・移した、Undo された)、
 * ドラッグはそこで終わる: 何も送らず、ポインターを放し、つかんでいた状態を捨てる。
 *
 * ドラッグを動かせるのも、確定できるのも、始めたポインターだけ。ポインターのキャプチャを失ったら (ブラウザが取り上げた、
 * 別の要素がつかんだ)、ドラッグは、確定せずに終わる: 始めたポインターが離れたことを、もう知ることができない。
 * Escape でも、ダイアログが出ても (窓を閉じようとした、など)、確定せずに終わる。
 */
export function useNoteDrag(clip: Clip, target: ClipTarget, lowest: number, run: (action: Action) => void): NoteDrag {
  const [held, setHeld] = useState<Drag | null>(null);
  const capture = useRef<Capture | null>(null);
  const drag = liveDrag(held, clip.notes);
  // つかんでいたノートがなくなった・動かされた。つかんでいた状態を捨てる (同じノートが Undo で戻ってきても、続きにしない)。
  if (held !== null && drag === null) setHeld(null);

  const release = useCallback(() => {
    const captured = capture.current;
    capture.current = null;
    if (captured?.element.hasPointerCapture(captured.pointerId) === true) {
      captured.element.releasePointerCapture(captured.pointerId);
    }
  }, []);

  // ドラッグしていないあいだは、ポインターをつかんでいない: 離した・やめたときも、つかんでいたノートがなくなったときも放す。
  const dragging = drag !== null;
  useEffect(() => {
    if (!dragging) release();
  }, [dragging, release]);

  // クリップごと閉じたとき (クリップが消えた、別の文書に替わった) も放す。
  useEffect(() => release, [release]);

  const follow = (d: Drag, e: Pointer): Drag => {
    // ノートの右端 (ノートの中にある) からでも、外側の欄を基準にする。
    const area = e.currentTarget.closest(".roll-grid, .roll-velocity");
    if (!area) return d;
    const box = area.getBoundingClientRect();
    return updateDrag(
      d,
      { x: e.clientX, y: e.clientY },
      { top: box.top, width: box.width, clipBeats: clip.length_beats, lowest },
    );
  };

  const begin = (kind: DragKind, id: NoteId) => (e: Pointer) => {
    const note = clip.notes.find((candidate) => candidate.id === id);
    if (e.button !== 0 || !note) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    capture.current = { element: e.currentTarget, pointerId: e.pointerId };
    const start = startDrag(kind, note, { x: e.clientX, y: e.clientY });
    // 強さの欄は押した瞬間にその高さへ動く。
    setHeld(kind === "velocity" ? follow(start, e) : start);
  };

  /** ドラッグを始めたポインターのイベントか。 */
  const ours = (e: Pointer) => capture.current?.pointerId === e.pointerId;

  // 右端のイベントは外側のノートにも伝わるので、二重に処理しないよう止める。
  const onPointerMove = (e: Pointer) => {
    e.stopPropagation();
    if (drag && ours(e)) setHeld(follow(drag, e));
  };

  const onPointerUp = (e: Pointer) => {
    e.stopPropagation();
    if (!drag || !ours(e)) return;
    setHeld(null);
    const command = dragCommand(drag, target);
    if (command) run(command);
  };

  const cancel = () => {
    setHeld(null);
  };
  // ドラッグのあいだ、「やめる」(Escape) を引き受ける: 何も送らずに、元の位置へ戻す。ダイアログが出たときも同じ。
  useKeyTarget({ cancel, interrupted: cancel }, { active: dragging });

  return {
    drag,
    begin,
    handlers: { onPointerMove, onPointerUp, onPointerCancel: cancel, onLostPointerCapture: cancel },
  };
}
