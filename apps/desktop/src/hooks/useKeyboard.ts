import { useEffect, useEffectEvent, useState } from "react";
import type { Action } from "../logic/action";
import { AREA_ATTRIBUTE, cycle, focusOf, OWNER_ATTRIBUTE, seenFrom, targetsOn } from "../logic/keyFocus";
import {
  createNoteClipboard,
  inRoll,
  resolveIn,
  type Effect,
  type KeyState,
  type Operation,
  type UiOp,
} from "../logic/keyPress";
import type { FileAction } from "../logic/fileRequests";
import type { Within } from "../logic/localOp";
import type { Slot } from "../logic/slots";
import { showKeptFocus } from "./useFocusKeeper";
import { useHeldKey } from "./useHeldKey";
import { KEY_TARGETS } from "./useKeyTarget";

/** キーの操作が動かすもの。どれも、画面のボタンが使うのと同じ口。 */
interface Wiring extends KeyState {
  /** いまのキーの付いた、操作の表 (src/hooks/useKeys.ts)。 */
  operations: readonly Operation[];
  /** ダイアログが出ているか (出ているあいだ、うしろの画面のキーは効かない)。 */
  modal: boolean;
  preferences: boolean;
  run: (action: Action) => void;
  /** クリップの欄でのキーは、欄に出ているものと、その口で決める。 */
  roll: Pick<Wiring, "view" | "run">;
  runFile: (action: FileAction) => void;
  select: (at: Slot) => void;
  lift: (lifted: Extract<UiOp, { type: "lift" }>["lifted"]) => void;
  showPreferences: (open: boolean) => void;
  showShortcuts: (open: boolean) => void;
  showSong: (open: boolean) => void;
  showExport: () => void;
}

/** フォーカスのある部品を変えるものか。部品を押して選ぶあいだは、効かせない (src/logic/pressInput.ts の `guarded`)。 */
const changesPart = (effect: Effect): boolean =>
  effect.kind !== "ui" || (effect.op.type === "local" && effect.op.op === "edit");

/** ダイアログの中で、フォーカスを次 (前) のボタン・欄 (と、スクロールする表) へ動かす。 */
function moveFocus(step: 1 | -1): void {
  const buttons = Array.from(
    document.querySelectorAll<HTMLElement>(
      ["button", "select", "input"]
        .map((field) => `[data-key-area="dialog"] ${field}:not(:disabled)`)
        .concat('[data-key-area="dialog"] [tabindex="0"]')
        .join(),
    ),
  );
  const next =
    buttons[
      cycle(
        buttons.length,
        buttons.findIndex((button) => button === document.activeElement),
        step,
      )
    ];
  next?.focus();
}

/** 探す広さの、いちばん外側の要素。 */
function rootOf(within: Within, from: Element | null): ParentNode | null {
  if (within === "window") return document;
  return from?.closest(`[${within === "owner" ? OWNER_ATTRIBUTE : AREA_ATTRIBUTE}]`) ?? null;
}

/**
 * 操作 `operation` の画面のボタンを、キーで押す。`from` は、フォーカスのある要素。ボタンは、自分で名乗った操作の名前だけで探す
 * (src/components/OpButton.tsx)。無い・2 つ以上ある・押せない・ダイアログのうしろにあるなら、何もしない。
 * フォーカスは動かさない (ポインターで押すと、ボタンに移る)。
 */
function pressOperation(operation: string, within: Within, from: Element | null): void {
  const found = rootOf(within, from)?.querySelectorAll<HTMLButtonElement>(`button[data-operation="${operation}"]`);
  const [button] = found ?? [];
  if (button === undefined || found?.length !== 1 || button.closest("[inert]") !== null) return;
  button.click();
}

/**
 * 窓のキー入力を受け取る、ただ 1 つのところ。どのキーが何をするかは src/logic/keymap.ts の表が決め、ここは、
 * その結果を、ボタンと同じ口 (`run` / `runFile`、選択、欄の開け閉め) に渡すだけ。キー専用の送り口は無い。
 *
 * 部品は `onKeyDown` を持たない (lint の aoto/no-key-listener)。場所は属性 (src/logic/keyFocus.ts) で、引き受ける操作は
 * src/hooks/useKeyTarget.ts で宣言する。
 */
export function useKeyboard(wiring: Wiring): void {
  const perform = (op: UiOp, path: readonly string[], from: Element | null) => {
    switch (op.type) {
      case "preferences":
        wiring.showPreferences(!wiring.preferences);
        return;
      case "shortcuts":
        wiring.showShortcuts(true);
        return;
      case "export":
        wiring.showExport();
        return;
      case "page":
        wiring.showSong(op.song);
        return;
      case "select":
        wiring.select(op.slot);
        return;
      case "lift":
        wiring.lift(op.lifted);
        return;
      case "copy":
        op.copy();
        return;
      case "local":
        KEY_TARGETS.handlerFor(op.op, path, wiring.modal)?.();
        return;
      case "press":
        pressOperation(op.operation, op.within, from);
        return;
      case "focus":
        moveFocus(op.step);
        return;
      default:
        op satisfies never;
    }
  };

  const { down, up, taken } = useHeldKey();
  const [clipboard] = useState(createNoteClipboard);

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    const from = event.target instanceof Element ? event.target : null;
    const path = seenFrom(from);
    if (KEY_TARGETS.typed(event, targetsOn(path))) {
      event.preventDefault();
      return;
    }
    const verdict = down(event, path);
    if (verdict === "swallow") {
      event.preventDefault();
      return;
    }
    if (event.key === "Alt") KEY_TARGETS.option(true);
    showKeptFocus();
    KEY_TARGETS.pressed(event.key, targetsOn(path), event.repeat);
    const focus = focusOf(path, wiring.modal, KEY_TARGETS);
    const there = inRoll(focus.area) ? wiring.roll : wiring;
    const resolved = resolveIn(wiring.operations, event, focus, { ...wiring, view: there.view, clipboard });
    if (resolved === null && verdict === "pass") return;
    event.preventDefault();
    if (resolved !== null) taken();
    const effect = resolved?.effect ?? null;
    if (effect === null || (verdict === "guarded" && changesPart(effect))) return;
    if (effect.kind === "file") wiring.runFile(effect.action);
    else if (effect.kind === "ui") perform(effect.op, targetsOn(path), from);
    else for (const action of effect.actions) there.run(action);
  });

  useEffect(() => {
    // Option は操作のキーではない (`chordOf`)。押しているあいだだけ、途中のドラッグが、移すを写すに替える。
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.key === "Alt") KEY_TARGETS.option(false);
      if (!up(event)) event.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, [up]);
}
