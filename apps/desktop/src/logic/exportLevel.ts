// 書き出す音の大きさを、何にそろえるか。
import type { ExportOrder } from "../types";

/** そろえる先。注文 (`ExportOrder`) の同じ名前の欄になる。 */
export type Aim = keyof Pick<ExportOrder, "normalize" | "lufs" | "true_peak">;

/** そろえるかと、そろえる先の大きさ (-60〜0)。 */
interface Target {
  on: boolean;
  at: number;
}

export type Aims = Readonly<Record<Aim, Target>>;

/** 画面に並べる順。 */
export const AIMS = [
  { aim: "normalize", operation: "export_normalize", field: "そろえるピーク", choice: "ピーク", unit: "dB" },
  {
    aim: "true_peak",
    operation: "export_true_peak",
    field: "そろえる True Peak",
    choice: "True Peak",
    unit: "dBTP",
  },
  { aim: "lufs", operation: "export_lufs", field: "そろえる LUFS", choice: "LUFS", unit: "LUFS" },
] as const satisfies readonly { aim: Aim; operation: string; field: string; choice: string; unit: string }[];

/** はじめは、どれにもそろえない。 */
export const FIRST_AIMS: Aims = {
  normalize: { on: false, at: -1 },
  true_peak: { on: false, at: -1 },
  lufs: { on: false, at: -14 },
};

/** `aim` だけを変えたもの。 */
export const aimed = (aims: Aims, aim: Aim, change: Partial<Target>): Aims => ({
  ...aims,
  [aim]: { ...aims[aim], ...change },
});

/** 選んだものだけの、注文の欄。 */
export const aimsOrder = ({ normalize, lufs, true_peak }: Aims): Pick<ExportOrder, Aim> => ({
  ...(normalize.on && { normalize: normalize.at }),
  ...(lufs.on && { lufs: lufs.at }),
  ...(true_peak.on && { true_peak: true_peak.at }),
});

/** 選んだもので、書き出しがどうなるか。どれにもそろえなければ null。 */
export function aimsNote(aims: Aims): string | null {
  const count = AIMS.filter(({ aim }) => aims[aim].on).length;
  if (count === 0) return null;
  const twice = "2 度鳴らすので、時間は倍";
  return count === 1 ? twice : `どれも超えない、いちばん大きいところまで。${twice}`;
}

/** 欄に打った大きさ。-60 から 0 までの数でなければ null。 */
export function parseTarget(typed: string): number | null {
  const text = typed.trim();
  const own = /^-?\d{1,2}(\.\d{1,2})?$/u.test(text) ? Number(text) : Number.NaN;
  return own >= -60 && own <= 0 ? own + 0 : null;
}
