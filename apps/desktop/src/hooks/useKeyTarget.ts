import { useEffect, useEffectEvent, useId } from "react";
import { createKeyTargets, keyTarget, type LocalHandlers } from "../logic/keyFocus";

/**
 * 部品が宣言した操作の置き場。窓にキーのリスナーは 1 つ (src/hooks/useKeyboard.ts) なので、置き場も 1 つ。
 */
export const KEY_TARGETS = createKeyTargets();

/**
 * この部品が引き受ける操作 (やめる = Escape、確定する = Enter、書き換えを始める = Enter / F2) を宣言する。
 * どのキーかは、部品は知らない (src/logic/keymap.ts が決める)。部品は、キーのリスナーを持たない。
 *
 * 戻り値の属性を、引き受ける要素に付ける: フォーカスがその中にあるとき、その操作がここへ来る。
 * 「やめる」は、フォーカスがどこにあっても、いちばん新しく宣言した部品へ来る (ドラッグ、開いている欄)。
 * ダイアログが出ているあいだは、ダイアログ自身 (`modal`) の宣言にだけ来る。
 * `active` が false のあいだは、宣言しない。
 */
export function useKeyTarget(
  handlers: LocalHandlers,
  { active = true, modal = false }: { active?: boolean; modal?: boolean } = {},
): ReturnType<typeof keyTarget> {
  const id = useId();
  const current = useEffectEvent(() => handlers);
  useEffect(() => (active ? KEY_TARGETS.declare(id, current, modal) : undefined), [id, active, modal]);
  return keyTarget(id);
}
