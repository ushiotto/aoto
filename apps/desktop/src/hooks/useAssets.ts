import { useCallback, useState } from "react";
import { pickAudioFile } from "../api";
import {
  assetRequest,
  importing,
  importingFound,
  importingInto,
  importingSeveral,
  locating,
  needsFile,
  VERIFY,
  type AssetAim,
} from "../logic/assets";
import { slotOf } from "../logic/foundImport";
import { foundWhy, type FoundWhy } from "../logic/foundWhy";
import type { Delivery } from "../logic/outbox";
import { objection, stated, type Stated } from "../logic/premiseFiles";
import { whyNot } from "../logic/refusal";
import type { Slot, SlotIds } from "../logic/slots";
import type { Asset, ImportTarget, SoundEntry, Spread, View } from "../types";

/** 送れるか: 直前の状態か、送れない理由。 */
type Ready = { current: View } | { why: string };

/** 送ったあと: 通ったあとの表示か、通らなかった理由 (アプリの答えがあれば、それも)。 */
type Performed = { view: View } | { why: string; delivery?: Delivery };

/** 見つけた音の取り込みの結果: 入ったスロット (スロットでなければ null) と、切り分けたスライスの数か、通らなかった理由。 */
type Placed = { at: Slot | null; slices?: number } | { why: FoundWhy };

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
  /** 見つけた音 `sound` を、`into` へ取り込む (無ければ、取り込むだけ)。返すのは、入ったスロットか、通らなかった理由。 */
  importFound: (seen: View, sound: Pick<SoundEntry, "path" | "seen">, into?: ImportTarget) => Promise<Placed>;
  /** ファイルを選んで、`asset` をそこから持ってくる。`replace` なら、中身が違っても差し替える。 */
  locate: (seen: View, asset: Asset, replace: boolean) => void;
  /** すべて、中身まで読んで確かめる。 */
  verify: (seen: View) => void;
  /** ファイルを選ばない依頼: 調べる・隔離する・戻す・集める。 */
  tidy: (seen: View, aim: AssetAim) => void;
  /** Finder から落ちたファイル `path` を取り込み、`into` に置く (なければ、取り込むだけ)。 */
  importDropped: (seen: View, path: string, into?: ImportTarget) => void;
  /** Finder から落ちたいくつものファイルを、この順に、1 つの編集で取り込む。`into` がなければ、取り込むだけ。返すのは、取り込めたか。 */
  importSeveral: (seen: View, paths: readonly string[], into?: Spread) => Promise<boolean>;
  /** 頼む前に断るわけを、下の帯に出す。 */
  refuse: (why: string) => void;
  /** 一覧を開く・閉じる。 */
  show: (open: boolean) => void;
  /** 写せなかったファイルの知らせを、片づける。 */
  closeBehind: () => void;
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
  closeBehind: () => void;
  /** 送らなかった理由を、下の帯に出す。 */
  failed: (error: string) => void;
}

/** Finder から落ちたファイルの取り込み: 1 つか、いくつもか。 */
function useDropped(
  start: (seen: View, aim: AssetAim, given?: string) => Promise<boolean>,
): Pick<AssetActions, "importDropped" | "importSeveral"> {
  const importDropped = useCallback(
    (seen: View, path: string, into?: ImportTarget) => {
      void start(seen, importingInto(into), path);
    },
    [start],
  );
  const importSeveral = useCallback(
    (seen: View, paths: readonly string[], into?: Spread) => start(seen, importingSeveral(paths, into)),
    [start],
  );
  return { importDropped, importSeveral };
}

/** 音声ファイルの操作。`wiring` の関数は、作り直されないものであること (useCallback)。 */
export function useAssets({ read, send, open, closeBehind, failed }: Wiring): AssetActions {
  const [problem, setProblem] = useState<AssetProblem | null>(null);

  /** 直前の状態を読み、`aim` がまだ押したときのもの (文書と相手) を指しているかを確かめる。 */
  const prepare = useCallback(
    async (seen: View, aim: AssetAim): Promise<Ready> => {
      const current = await read();
      if (current === null) return { why: "アプリの状態を読めませんでした。もう 1 度実行してください" };
      const why = objection(aim, seen, current);
      // 文書が替わると、一覧も欄も閉じている。下の帯にも出す。
      if (why !== null && seen.document !== current.document) failed(why);
      return why === null ? { current } : { why };
    },
    [read, failed],
  );
  /** 確かめた状態のまま送る。ファイルを選んでいるあいだに文書が替わったら、アプリが断る。 */
  const deliver = useCallback(
    async (seen: View, current: View, aim: AssetAim, path: string): Promise<Performed> => {
      const delivery = await send(current, stated(assetRequest(aim, current, path), seen, current));
      return delivery.sent && delivery.outcome.ok
        ? { view: delivery.outcome.view }
        : { why: whyNot(delivery), delivery };
    },
    [send],
  );
  const start = useCallback(
    async (seen: View, aim: AssetAim, given?: string): Promise<boolean> => {
      setProblem(null);
      const run = async (): Promise<Performed | null> => {
        const ready = await prepare(seen, aim);
        if ("why" in ready) return ready;
        const path = needsFile(aim) ? (given ?? (await pickAudioFile())) : "";
        // 選ぶのをやめたら、何も言わない。
        return path === null ? null : deliver(seen, ready.current, aim, path);
      };
      // ファイルを選ぶダイアログが開けない、なども、理由として出す。
      const result = await run().catch((error: unknown) => ({ why: String(error) }));
      if (result === null) return false;
      if ("why" in result) setProblem({ document: seen.document, text: result.why });
      return "view" in result;
    },
    [prepare, deliver],
  );

  const importFile = useCallback((seen: View, slot?: SlotIds) => start(seen, importing(slot)), [start]);
  const importFound = useCallback(
    async (seen: View, sound: Pick<SoundEntry, "path" | "seen">, into?: ImportTarget): Promise<Placed> => {
      const aim = importingFound(sound, into);
      const run = async (): Promise<Performed> => {
        const ready = await prepare(seen, aim);
        return "why" in ready ? ready : deliver(seen, ready.current, aim, sound.path);
      };
      const result = await run().catch((error: unknown): Performed => ({ why: String(error) }));
      if ("view" in result) {
        const { imported } = result.view;
        return { at: slotOf(imported), ...(imported?.slices !== undefined && { slices: imported.slices }) };
      }
      const { why, delivery } = result;
      return { why: delivery ? foundWhy(delivery, sound.path) : { text: why, full: why, lost: false } };
    },
    [prepare, deliver],
  );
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
  const tidy = useCallback(
    (seen: View, aim: AssetAim) => {
      void start(seen, aim);
    },
    [start],
  );
  const dropped = useDropped(start);
  const show = useCallback(
    (shown: boolean) => {
      setProblem(null);
      open(shown);
    },
    [open],
  );
  return {
    importFile,
    importFound,
    ...dropped,
    refuse: failed,
    locate,
    verify,
    tidy,
    show,
    closeBehind,
    problem,
  };
}
