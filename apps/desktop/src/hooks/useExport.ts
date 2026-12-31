import { useCallback, useState } from "react";
import { pickFileToExport, pickNewFolder } from "../api";
import {
  choicesIn,
  exportOrder,
  exportRequest,
  FIRST_CHOICES,
  suggestedName,
  unready,
  type ExportChoices,
  type Rate,
} from "../logic/exportOrder";
import { leftOut, type Exported, type Unexported } from "../logic/exportReport";
import { launched } from "../logic/launching";
import type { Delivery } from "../logic/outbox";
import { whyNot } from "../logic/refusal";
import type { AsideRequest } from "../logic/request";
import { useLatest } from "./useLatest";
import type { ExportOrder, Job, JobId, SceneId, View } from "../types";

/** 終わった書き出しの知らせ: 結果か、途中で通らなくなった理由。 */
export type ExportEnd = Exported | Unexported;

/** 音の書き出しの操作。注文 1 つが、依頼 1 つ (`aoto --live render`)。 */
export interface ExportActions {
  /** 選んだこと。アプリが動いているあいだだけ覚える。 */
  choices: ExportChoices;
  choose: (change: Partial<ExportChoices>) => void;
  /** 選んである保存先。まだなら null (始めるときに尋ねる)。 */
  out: string | null;
  /** 保存先を選び直す。 */
  place: (seen: View) => void;
  /** 選んだとおりに書き出す。アプリが始めたら、ダイアログを閉じる。始められなければ、理由を出して、保存先は残す。 */
  start: (seen: View, on: { scene: SceneId | null; rate: Rate }) => void;
  /** 始められなかった理由。 */
  problem: string | null;
  /** ダイアログを開く・閉じる。開くと、いま見ている画面 (曲かシーン) を、書き出すものにする。 */
  show: (open: boolean) => void;
  /** 終わった書き出しの知らせ。片づけたら null。 */
  end: ExportEnd | null;
  putAway: () => void;
}

interface Wiring {
  /** 文書の外の依頼を送り、仕事になったら、その名前を `begun` に渡し、終わりまで待って、結果を下の帯に出す。 */
  send: (build: () => AsideRequest | null, quiet?: boolean, begun?: (job: JobId) => void) => Promise<Delivery>;
  /** ダイアログの開け閉めを、画面の状態に伝える。 */
  open: (open: boolean) => void;
  /** いま描かれている文書。 */
  document: View["document"] | null;
  /** 曲の画面を開いているか。 */
  song: boolean;
  /** 進んでいる書き出し。 */
  running: Job | null;
}

/** 終わりを、知らせにする。利用者がやめたもの (`cancelled`) は、知らせない。 */
function endOf(asked: View["document"], { out, format }: ExportOrder, delivery: Delivery): ExportEnd | null {
  if (delivery.sent && delivery.outcome.ok) {
    const { exported: report, document, project } = delivery.outcome.view;
    if (report === undefined) return null;
    // 書き出しているあいだに文書が替わっていたら、同じ番号は、別の音を指す。
    return { out, format, report, left: document === asked ? leftOut(report, project.assets) : [] };
  }
  if (delivery.sent && !delivery.outcome.ok && delivery.outcome.refusal.kind === "cancelled") return null;
  return { out, why: whyNot(delivery) };
}

/** 音の書き出し。`send` と `open` は、作り直されないものであること (useCallback)。 */
export function useExport({ send, open, document, song, running }: Wiring): ExportActions {
  const [choices, setChoices] = useState(FIRST_CHOICES);
  const [out, setOut] = useState<string | null>(null);
  const [last, setLast] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isAsking, setAsking] = useState(false);
  const [end, setEnd] = useState<ExportEnd | null>(null);
  // 列で待つ依頼が、送る直前に見る、いまの文書。
  const { read: current } = useLatest(document);

  // 文書が替わるとダイアログは閉じ、開くときに必ずここを通る。だから、別の文書のシーンと範囲を忘れるのは、ここだけでよい。
  const choose = useCallback(
    (change: Partial<ExportChoices>) => {
      setProblem(null);
      if (change.stems !== undefined) {
        // ファイルとフォルダでは、保存先の選び方が違う。
        setOut(null);
        setLast(null);
      }
      setChoices((now) => ({ ...(document === null ? now : choicesIn(now, document)), ...change }));
    },
    [document],
  );

  const pick = useCallback(
    async (seen: View): Promise<string | null> => {
      const ask = choices.stems ? pickNewFolder : pickFileToExport;
      const picked = await ask(out ?? last ?? suggestedName(seen.path, choices.stems));
      if (picked !== null) setOut(picked);
      return picked;
    },
    [choices.stems, out, last],
  );

  /** 1 度に 1 つ: 保存先を選んでいるあいだと、答えを待つあいだは、もう 1 度押しても始めない。 */
  const once = useCallback(
    (run: () => Promise<void>) => {
      if (isAsking) return;
      setAsking(true);
      setProblem(null);
      run()
        .catch((error: unknown) => {
          setProblem(String(error));
        })
        .finally(() => {
          setAsking(false);
        });
    },
    [isAsking],
  );

  const place = useCallback(
    (seen: View) => {
      once(async () => {
        await pick(seen);
      });
    },
    [once, pick],
  );

  /** 注文を送り、始まるか、断られるまで待つ。終わりは、あとで知らせる。 */
  const launch = useCallback(
    (asked: View["document"], order: ExportOrder) =>
      launched(
        // 尋ねているあいだか、列で待つあいだに、別の文書に替わっていたら、送らない。
        (begun) => send(() => (current() === asked ? exportRequest(order) : null), false, begun),
        {
          begun: () => {
            // 置き換えてよいかは、書き出すたびに尋ねる: 次は、また保存先から。
            setOut(null);
            // ステムのフォルダは、もうある: 次は、また新しい名前から。
            setLast(order.stems === true ? null : order.out);
            setEnd(null);
            open(false);
          },
          refused: (delivery) => {
            setProblem(whyNot(delivery));
          },
          ended: (delivery) => {
            setEnd(endOf(asked, order, delivery));
          },
        },
      ),
    [send, open, current],
  );

  const start = useCallback(
    (seen: View, on: { scene: SceneId | null; rate: Rate }) => {
      if (unready(choices, seen, running) !== null) return;
      once(async () => {
        const path = out ?? (await pick(seen));
        const order = path === null ? null : exportOrder(choices, on, path);
        if (order !== null) await launch(seen.document, order);
      });
    },
    [choices, running, once, out, pick, launch],
  );

  const show = useCallback(
    (shown: boolean) => {
      setProblem(null);
      if (shown) choose({ what: song ? "song" : "scene" });
      open(shown);
    },
    [choose, open, song],
  );
  const putAway = useCallback(() => {
    setEnd(null);
  }, []);
  return { choices, choose, out, place, start, problem, show, end, putAway };
}
