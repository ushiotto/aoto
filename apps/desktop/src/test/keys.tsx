// 部品だけを描くテストに、窓のキーのリスナー (src/hooks/useKeyboard.ts) を付ける。
// 部品はキーのリスナーを持たないので、これが無いと、どのキーも効かない。
import type { ReactNode } from "react";
import { useKeyboard } from "../hooks/useKeyboard";

const nothing = () => {};

export function Keys({ children }: { children: ReactNode }) {
  useKeyboard({
    view: null,
    selected: null,
    modal: false,
    preferences: false,
    run: nothing,
    runFile: nothing,
    select: nothing,
    showPreferences: nothing,
    showShortcuts: nothing,
  });
  return children;
}
