import { useEffect, useState, useSyncExternalStore } from "react";
import { createAsker } from "../logic/tableAsking";
import { cutObjection, FIRST_CUT, questionOf, recut, reportOn, whyCutWaits, type CutChoices } from "../logic/tableCut";
import type { TableCutReport, Track, View } from "../types";
import { useAfter } from "./useAfter";
import type { TableTools } from "./useSoundFiles";

export interface TableCutting {
  choices: CutChoices;
  /** 選び直す。値が決まったときだけ (ドラッグの途中では呼ばない)。 */
  choose: (change: Partial<CutChoices>) => void;
  /** 最後の答え。`stale` なら、いま選んでいるものの答えではない。 */
  report: TableCutReport | null;
  stale: boolean;
  /** いま切れないわけ。切れるなら null。 */
  waits: string | null;
  /** 切れなかったわけ。無ければ null。 */
  said: string | null;
  /** 選んだとおりに切る。`waits` が null のときにだけ呼ぶ (ボタンは、そうでなければ押せない)。 */
  cut: () => void;
  /** 切る WAV を選んでもらう。 */
  pickFile: () => void;
}

/** 音から表を切る欄 1 つ。閉じたら、尋ねている途中のものはやめる。 */
export function useTableCut(view: View, track: Track, cuts: TableTools): TableCutting {
  const { job } = cuts;
  const [choices, setChoices] = useState(FIRST_CUT);
  /** 読み直した回数。ファイルは、選び方が同じでも、中身が替わっていることがある。 */
  const [turn, setTurn] = useState(0);
  const [isCutting, setCutting] = useState(false);
  const [said, setSaid] = useState<string | null>(null);
  const after = useAfter();
  const [asker] = useState(() => createAsker({ stop: cuts.stop, after }));
  const { answer, refused, other } = useSyncExternalStore(asker.subscribe, asker.state);
  const objection = cutObjection(choices);
  const question = objection === null ? `${questionOf(view, choices)}\n${turn}` : null;

  // 描くたびに伝える。同じことなら、何も起きない。切っているあいだは、その仕事が場所を取っていて、答えはもうある。
  useEffect(() => {
    if (!isCutting) asker.want({ question, job, ask: (begun) => cuts.ask(view, track, choices, begun) });
  });
  useEffect(() => asker.leave, [asker]);

  const stale = answer === null || answer.question !== question;
  const waiting = whyCutWaits(other) ?? (stale ? "切るところを調べています" : null);
  const report = reportOn(answer, view, choices);
  const start = async (shown: TableCutReport) => {
    setSaid(null);
    setCutting(true);
    const uncut = await cuts.cut(view, track, choices, shown);
    setSaid(uncut?.why ?? null);
    if (uncut?.reread === true) setTurn((now) => now + 1);
    setCutting(false);
  };
  const choose = (change: Partial<CutChoices>) => {
    setSaid(null);
    setChoices((now) => recut(now, change));
  };
  const pickFile = async () => {
    // ファイルを選ぶダイアログが開けないのも、理由として出す。
    try {
      const path = await cuts.pick();
      if (path === null) return;
      // 同じファイルを選び直したら、書き換えたものかもしれない。
      setTurn((now) => now + 1);
      choose({ source: { type: "file", path } });
    } catch (error) {
      setSaid(String(error));
    }
  };
  return {
    choices,
    choose,
    report,
    stale,
    waits: objection ?? refused?.why ?? (isCutting ? "切っています" : waiting),
    said,
    cut: () => {
      if (report !== null) void start(report);
    },
    pickFile: () => {
      void pickFile();
    },
  };
}
