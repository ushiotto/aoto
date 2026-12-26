import { useCallback, useState } from "react";
import { pickAudioFile } from "../api";
import { assetRequest, importing, locating, needsFile, VERIFY, type AssetAim } from "../logic/assets";
import type { Delivery } from "../logic/outbox";
import { objection, stated, type Stated } from "../logic/premise";
import { whyNot } from "../logic/refusal";
import type { SlotIds } from "../logic/slots";
import type { Asset, View } from "../types";

/**
 * 音声ファイルの操作。どれも依頼 1 つで、アプリの仕事になる (進み具合とやめるボタンは、下の帯と一覧に出る)。
 * `seen` は、押したときに見ていた表示: 別の文書に替わっていたら、ファイルを尋ねる前にやめる。
 */
export interface AssetActions {
  /**
   * ファイルを選んで、取り込む。`slot` があれば、その空のスロットに置く。無ければ取り込むだけで、どのサンプラーの音も変えない。
   * 返すのは、取り込めたか。
   */
  importFile: (seen: View, slot?: SlotIds) => Promise<boolean>;
  /** ファイルを選んで、`asset` をそこから持ってくる。`replace` なら、中身が違っても差し替える。 */
  locate: (seen: View, asset: Asset, replace: boolean) => void;
  /** すべて、中身まで読んで確かめる。 */
  verify: (seen: View) => void;
  /** 一覧を開く・閉じる。 */
  show: (open: boolean) => void;
  /** 直前の操作が通らなかった理由と、その文書。 */
  problem: AssetProblem | null;
}

interface AssetProblem {
  document: string;
  text: string;
}

/** 表示 `view` の文書での、直前の操作が通らなかった理由。前の文書のものは、出さない。 */
export const problemIn = ({ problem }: Pick<AssetActions, "problem">, view: View): string | null =>
  problem?.document === view.document ? problem.text : null;

interface Wiring {
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、終わりまで待って、結果を下の帯に出す。 */
  send: (current: View, request: Stated | null) => Promise<Delivery>;
  /** 一覧の開け閉めを、画面の状態に伝える。 */
  open: (open: boolean) => void;
  /** 送らなかった理由を、下の帯に出す。 */
  failed: (error: string) => void;
}

/** 音声ファイルの操作。`wiring` の関数は、作り直されないものであること (useCallback)。 */
export function useAssets({ read, send, open, failed }: Wiring): AssetActions {
  const [problem, setProblem] = useState<AssetProblem | null>(null);

  /**
   * 選ぶ直前の状態を読み、`aim` がまだ押したときのもの (文書と相手) を指しているかを確かめてから、選んでもらい、送る。
   * 選んでいるあいだに文書が替わったら、アプリが断る。返すのは、通らなかった理由か、`"done"`・`"given_up"` (選ぶのをやめた)。
   */
  const perform = useCallback(
    async (seen: View, aim: AssetAim): Promise<"done" | "given_up" | { why: string }> => {
      const current = await read();
      if (current === null) return { why: "アプリの状態を読めませんでした。もう 1 度実行してください" };
      const why = objection(aim, seen, current);
      if (why !== null) {
        // 文書が替わると、一覧も欄も閉じている。下の帯にも出す。
        if (seen.document !== current.document) failed(why);
        return { why };
      }
      const path = needsFile(aim) ? await pickAudioFile() : "";
      if (path === null) return "given_up";
      const delivery = await send(current, stated(assetRequest(aim, current, path), seen, current));
      return delivery.sent && delivery.outcome.ok ? "done" : { why: whyNot(delivery) };
    },
    [read, send, failed],
  );
  const start = useCallback(
    async (seen: View, aim: AssetAim): Promise<boolean> => {
      setProblem(null);
      // ファイルを選ぶダイアログが開けない、なども、理由として出す。
      const result = await perform(seen, aim).catch((error: unknown) => ({ why: String(error) }));
      if (typeof result !== "string") setProblem({ document: seen.document, text: result.why });
      return result === "done";
    },
    [perform],
  );

  const importFile = useCallback((seen: View, slot?: SlotIds) => start(seen, importing(slot)), [start]);
  const locate = useCallback(
    (seen: View, asset: Asset, replace: boolean) => {
      void start(seen, locating(asset, replace));
    },
    [start],
  );
  const verify = useCallback(
    (seen: View) => {
      void start(seen, VERIFY);
    },
    [start],
  );
  const show = useCallback(
    (shown: boolean) => {
      setProblem(null);
      open(shown);
    },
    [open],
  );
  return { importFile, locate, verify, show, problem };
}
