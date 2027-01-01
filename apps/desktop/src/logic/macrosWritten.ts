// 回したマクロが、どの線になったか: マクロの線 1 本と、それでは聞こえたとおりにならない先の、自分の線。React にも Tauri にも依存しない。
import type { MacroWritten, Project } from "../types";
import { lineText } from "./aftermath";
import { macroText } from "./macros";

/** 並べる先の名前の数。残りは、いくつあるかだけを言う。 */
const SHOWN = 4;

/** マクロ 1 つの文。 */
export function macroWrittenText(project: Project, { macro, line, beside }: MacroWritten): string {
  const name = `マクロ「${macroText(project, macro)}」`;
  if (beside.length === 0) return `${name}の動きは、マクロの線 1 本に書きました`;
  const names = beside
    .slice(0, SHOWN)
    .map((target) => `「${lineText(project, target)}」`)
    .join("");
  const rest = beside.length > SHOWN ? `、ほか ${beside.length - SHOWN} つ` : "";
  return line
    ? `${name}の動きは、マクロの線 1 本と、${names}${rest}の自分の線 ${beside.length} 本に書きました`
    : `${name}の動きは、${names}${rest}の自分の線 ${beside.length} 本に書きました (マクロの線は書いていません)`;
}

/** 言わなければ分からないことだけ: 先の自分の線も書いたマクロ。 */
export const besideNotes = (project: Project, macros: readonly MacroWritten[] = []): readonly string[] =>
  macros.filter(({ beside }) => beside.length > 0).map((own) => macroWrittenText(project, own));
