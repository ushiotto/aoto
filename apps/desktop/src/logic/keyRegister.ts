// キーの登録簿 (src/logic/keymap.ts) のうち、アプリと CLI が要るもの: キーのある操作の名前・呼び名・既定のキー・効く場所・替えられない理由。
// crates/aoto-file/src/keys/register.json は、ここから作る (src/logic/keyRegister.test.ts)。
import type { Operation } from "./keyPress";
import { keyText } from "./keyText";

export const keyRegister = (operations: readonly Operation[]) =>
  operations
    .filter(({ chords }) => chords.length > 0)
    .map(({ id, label, chords, areas, fixed }) => ({
      id,
      label,
      keys: Array.from(new Set(chords.map((chord) => keyText(chord)))),
      areas,
      // 替えられるなら undefined: JSON には、項目ごと出ない。
      fixed,
    }));
