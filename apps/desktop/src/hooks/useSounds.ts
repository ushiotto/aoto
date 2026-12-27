import { useEffect, useMemo, useRef, useState } from "react";
import { pickFolder } from "../api";
import { plain } from "../logic/plainText";
import { whyNot } from "../logic/refusal";
import type { OutsideRequest } from "../logic/request";
import { listOf, SHELF, type SoundList } from "../logic/soundPages";
import { addFolder, removeFolder, SOUND_SCAN } from "../logic/sounds";
import { createSoundSearch, type SearchDeps } from "../logic/soundSearch";
import type { Job } from "../types";
import type { DocumentSession } from "./useDocumentSession";

/** 音のフォルダと、音を探すこと。どれも依頼 1 つ。文書の外のことなので、文書が替わっても続く。 */
export interface SoundActions {
  list: SoundList;
  /** 打った文字で探す。 */
  search: (typed: string) => void;
  /** はじめから探し直す。 */
  again: () => void;
  /** 上から `rows` 個まで、読んであるようにする。 */
  need: (rows: number) => void;
  /** 欄が出た: 探す。 */
  open: () => void;
  /** 欄が消えた: もう探さない。 */
  close: () => void;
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

export function useSounds({ send, after, job, sounded }: Wiring): SoundActions {
  const [list, setList] = useState(() => listOf(SHELF));
  const [acting, setActing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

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

  useEffect(() => {
    if (sounded > 0) pages.again();
  }, [sounded, pages]);

  const actions = useMemo(() => {
    /** フォルダの依頼を送り、探し直す。通ったら、答えにあるフォルダと索引の状態を出す。通らなくても、変わっているかもしれない。 */
    const act = async (request: OutsideRequest): Promise<boolean> => {
      setProblem(null);
      const delivery = await deps.send(request, false);
      const report = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.sounds : undefined;
      if (report === undefined) {
        setProblem(plain(whyNot(delivery)));
        pages.again();
      } else {
        pages.heard(report);
      }
      return report !== undefined;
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
        void pages.between(() => act(removeFolder(path)));
      },
      scan: () => {
        setActing(true);
        void act(SOUND_SCAN).finally(() => {
          setActing(false);
        });
      },
    };
  }, [deps, pages]);

  const { open, close, ask, again, need } = pages;
  return { list, search: ask, again, need, open, close, ...actions, acting, problem };
}
