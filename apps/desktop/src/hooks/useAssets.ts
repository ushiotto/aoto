import { useCallback, useState } from "react";
import { pickAudioFile } from "../api";
import {
  forgotten,
  importRequest,
  locateRequest,
  NOT_VERIFIED,
  VERIFY,
  verifiedIn,
  type Verified,
} from "../logic/assets";
import type { Delivery } from "../logic/outbox";
import { whyNot } from "../logic/refusal";
import type { Asset, Request, View } from "../types";

/** 音声ファイルの操作。どれも依頼 1 つで、アプリの仕事になる (進み具合とやめるボタンは、下の帯と一覧に出る)。 */
export interface AssetActions {
  /** ファイルを選んで、取り込む。取り込むだけで、どのサンプラーの音も変えない。 */
  importFile: () => void;
  /** ファイルを選んで、`asset` をそこから持ってくる。`replace` なら、中身が違っても差し替える。 */
  locate: (asset: Asset, replace: boolean) => void;
  /** すべて、中身まで読んで確かめる。 */
  verify: () => void;
  /** 一覧を開く・閉じる。 */
  show: (open: boolean) => void;
  /** 確かめた結果。 */
  verified: Verified;
  /** 直前の操作が通らなかった理由。 */
  problem: string | null;
}

interface Wiring {
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、終わりまで待って、結果を下の帯に出す。 */
  send: (seen: View, request: Request) => Promise<Delivery>;
  /** 一覧の開け閉めを、画面の状態に伝える。 */
  open: (open: boolean) => void;
}

/** 送る依頼か、送らない理由。選ぶのをやめたら null。 */
type Asked = Request | { problem: string } | null;

/** 音声ファイルの操作。`wiring` の関数は、作り直されないものであること (useCallback)。 */
export function useAssets({ read, send, open }: Wiring): AssetActions {
  const [verified, setVerified] = useState(NOT_VERIFIED);
  const [problem, setProblem] = useState<string | null>(null);

  /** 選ぶ直前の状態を読み、それを前提に送る: 選んでいるあいだに文書が替わったら、アプリが断る。通ったら、そのあとの表示を返す。 */
  const perform = useCallback(
    async (ask: (current: View) => Promise<Asked>): Promise<View | null> => {
      setProblem(null);
      const current = await read();
      if (current === null) {
        setProblem("アプリの状態を読めませんでした。もう 1 度実行してください");
        return null;
      }
      const asked = await ask(current);
      if (asked === null) return null;
      if ("problem" in asked) {
        setProblem(asked.problem);
        return null;
      }
      const delivery = await send(current, asked);
      if (delivery.sent && delivery.outcome.ok) return delivery.outcome.view;
      setProblem(whyNot(delivery));
      return null;
    },
    [read, send],
  );
  const start = useCallback(
    async (ask: (current: View) => Promise<Asked>, then: (view: View) => void = () => {}) => {
      try {
        const view = await perform(ask);
        if (view !== null) then(view);
      } catch (error: unknown) {
        // ファイルを選ぶダイアログが開けない、など。
        setProblem(String(error));
      }
    },
    [perform],
  );

  const importFile = useCallback(() => {
    void start(async (current) => {
      const path = await pickAudioFile();
      return path === null ? null : importRequest(current, path);
    });
  }, [start]);
  const locate = useCallback(
    (asset: Asset, replace: boolean) => {
      void start(
        async (current) => {
          const path = await pickAudioFile();
          if (path === null) return null;
          return (
            locateRequest(asset, current, path, replace) ?? {
              problem: "見ていた音声ファイルが、もう無いか、別の中身に替わっています。一覧から選び直してください",
            }
          );
        },
        (view) => {
          setVerified((before) => forgotten(before, view.document, asset));
        },
      );
    },
    [start],
  );
  const verify = useCallback(() => {
    void start(
      () => Promise.resolve(VERIFY),
      (view) => {
        setVerified((before) => verifiedIn(view) ?? before);
      },
    );
  }, [start]);
  const show = useCallback(
    (shown: boolean) => {
      setProblem(null);
      open(shown);
    },
    [open],
  );
  return { importFile, locate, verify, show, verified, problem };
}
