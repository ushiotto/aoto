// 部品だけを描くテストに、窓のキーのリスナー (src/hooks/useKeyboard.ts) を付ける。
// 部品はキーのリスナーを持たないので、これが無いと、どのキーも効かない。
import type { ReactNode } from "react";
import { useKeyboard } from "../hooks/useKeyboard";
import { OPERATIONS } from "../logic/keymap";

const nothing = () => {};

export function Keys({ children }: { children: ReactNode }) {
  useKeyboard({
    operations: OPERATIONS,
    view: null,
    selected: null,
    lifted: null,
    modal: false,
    preferences: false,
    roll: { view: null, run: () => {} },
    run: nothing,
    runFile: nothing,
    select: nothing,
    lift: nothing,
    showPreferences: nothing,
    showShortcuts: nothing,
    showSong: nothing,
    showExport: nothing,
  });
  return children;
}
