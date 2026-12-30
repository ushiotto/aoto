import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { pickFolder } from "../api";
import { plain } from "../logic/plainText";
import { whyNot } from "../logic/refusal";
import type { OutsideRequest } from "../logic/request";
import { cancelJobRequest } from "../logic/jobs";
import { listOf, SHELF, type Chosen, type SoundList } from "../logic/soundPages";
import { addFolder, removeFolder, SOUND_SCAN } from "../logic/sounds";
import { createSoundSearch, type SearchDeps } from "../logic/soundSearch";
import type { DocumentSession } from "./useDocumentSession";

/** 音のフォルダと、音を探すこと。どれも依頼 1 つ。文書の外のことなので、文書が替わっても続く。 */
export interface SoundActions {
  list: SoundList;
  /** 打った文字で探す。選んでいたものは、そこで終わる: 同じ言葉に戻しても、戻らない。 */
  search: (typed: string) => void;
  /** 長さなどで絞る。選んでいたものは、`search` と同じに終わる。 */
  filter: (filter: SoundList["filter"]) => void;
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
  /** 一覧で選んだ音。欄を閉じても残る。 */
  chosen: Chosen | null;
  choose: (chosen: Chosen) => void;
  /** 音の仕事を頼む口と、やめる口。 */
  jobs: Pick<SearchDeps, "send" | "cancel">;
  /** フォルダを足している・調べているか (画面が頼んだもの)。 */
  acting: boolean;
  /** フォルダの操作が通らなかった理由。 */
  problem: string | null;
}

interface Wiring extends Pick<DocumentSession, "send"> {
  /** 画面の外が、フォルダか索引を変えた回数。 */
  sounded: number;
}

export function useSounds({ send, sounded }: Wiring): SoundActions {
  const [list, setList] = useState(() => listOf(SHELF));
  const [chosen, choose] = useState<Chosen | null>(null);
  const [acting, setActing] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  // 探す手順は 1 つだけ作るので、送る口は、いつも最後に描いたときのものを読む。
  const latest = useRef(send);
  useEffect(() => {
    latest.current = send;
  });
  const [deps] = useState<SearchDeps>(() => ({
    send: (request, quiet, begun) => latest.current(() => request, quiet, begun),
    cancel: (job) => {
      void latest.current(() => cancelJobRequest(job), true);
    },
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
      const delivery = await latest.current(() => request);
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
          const folder = await pickFolder();
          return folder !== null && (await act(addFolder(folder)));
        } catch (error) {
          setProblem(String(error));
          return false;
        } finally {
          setActing(false);
        }
      },
      remove: (path: string) => {
        void act(removeFolder(path));
      },
      scan: () => {
        setActing(true);
        void act(SOUND_SCAN).finally(() => {
          setActing(false);
        });
      },
    };
  }, [pages]);

  const { open, close, ask, narrow, again, need } = pages;
  const search = useCallback(
    (typed: string) => {
      choose(null);
      ask(typed);
    },
    [ask],
  );
  const filter = useCallback(
    (next: SoundList["filter"]) => {
      choose(null);
      narrow(next);
    },
    [narrow],
  );
  return { list, search, filter, again, need, open, close, ...actions, chosen, choose, jobs: deps, acting, problem };
}
