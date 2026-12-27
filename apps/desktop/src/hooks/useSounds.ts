import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { pickFolder } from "../api";
import { whyNot } from "../logic/refusal";
import type { OutsideRequest } from "../logic/request";
import { addFolder, removeFolder, SOUND_SCAN } from "../logic/sounds";
import { createSoundSearch, NO_SOUNDS, type SearchDeps, type SoundList } from "../logic/soundSearch";
import type { Job } from "../types";
import type { DocumentSession } from "./useDocumentSession";

/** 音のフォルダと、音を探すこと。どれも依頼 1 つ。文書の外のことなので、文書が替わっても続く。 */
export interface SoundActions {
  list: SoundList;
  /** 探す欄の文字。 */
  typed: string;
  /** 打った文字で探す。 */
  search: (typed: string) => void;
  /** はじめから探し直す。 */
  again: () => void;
  /** 上から `rows` 個まで、読んであるようにする。 */
  need: (rows: number) => void;
  /** 欄が出た: 探す。欄が消えたら、返す関数を呼ぶ。 */
  watch: () => () => void;
  /** フォルダを選んでもらい、見るフォルダに足す。足せたら true。中身は、まだ調べない。 */
  add: () => Promise<boolean>;
  /** 見るフォルダから外す。中のファイルには触らない。 */
  remove: (path: string) => void;
  /** フォルダを調べて、索引を作り直す。 */
  scan: () => void;
  /** フォルダを足している・調べているか (画面が頼んだもの)。 */
  acting: boolean;
  /** フォルダの操作が通らなかった理由。 */
  problem: string | null;
}

interface Wiring extends Pick<DocumentSession, "send" | "after"> {
  /** いま進んでいる仕事。 */
  job: Job | null;
  /** 画面の外が、フォルダか索引を変えた回数。 */
  sounded: number;
}

const now = <Done>(run: () => Promise<Done>) => run();

export function useSounds({ send, after, job, sounded }: Wiring): SoundActions {
  const [list, setList] = useState(NO_SOUNDS);
  const [typed, setTyped] = useState("");
  const [acting, setActing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const watchers = useRef(0);

  // 探す手順は 1 つだけ作るので、送る口と進んでいる仕事は、いつも最後に描いたときのものを読む。
  const latest = useRef({ send, job });
  useEffect(() => {
    latest.current = { send, job };
  });
  const [deps] = useState<SearchDeps>(() => ({
    send: (request, quiet) => latest.current.send(() => request, quiet),
    after,
    blocked: () => latest.current.job !== null && latest.current.job.kind !== "sounds",
    changed: setList,
  }));
  const [pages] = useState(() => createSoundSearch(deps));

  const outside = useEffectEvent(() => {
    if (watchers.current > 0) pages.again();
  });
  useEffect(() => {
    if (sounded > 0) outside();
  }, [sounded]);

  const actions = useMemo(() => {
    /** フォルダの依頼を送る。通ったら、答えにあるフォルダと索引の状態を出す。 */
    const act = async (request: OutsideRequest): Promise<boolean> => {
      setProblem(null);
      const delivery = await deps.send(request, false);
      const report = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.sounds : undefined;
      if (report === undefined) setProblem(whyNot(delivery));
      else pages.heard(report);
      return report !== undefined;
    };
    /** 並んでいる音が変わる操作。通らなくても、変わっているかもしれない。 */
    const change = async (request: OutsideRequest, during = now) => {
      await during(() => act(request));
      pages.again();
    };
    return {
      add: async () => {
        setActing(true);
        try {
          const chosen = await pickFolder();
          return chosen !== null && (await act(addFolder(chosen)));
        } catch (error) {
          setProblem(String(error));
          return false;
        } finally {
          setActing(false);
        }
      },
      remove: (path: string) => {
        void change(removeFolder(path), pages.between);
      },
      scan: () => {
        setActing(true);
        void change(SOUND_SCAN).finally(() => {
          setActing(false);
        });
      },
    };
  }, [deps, pages]);

  const search = useCallback(
    (words: string) => {
      setTyped(words);
      pages.ask(words);
    },
    [pages],
  );
  const watch = useCallback(() => {
    watchers.current += 1;
    pages.again();
    return () => {
      watchers.current -= 1;
      pages.need(0);
    };
  }, [pages]);
  return { list, typed, search, again: pages.again, need: pages.need, watch, ...actions, acting, problem };
}
