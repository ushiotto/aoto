import { useCallback, useMemo, useRef, useState } from "react";
import { pickFolder } from "../api";
import type { Delivery } from "../logic/outbox";
import { objection, stated, type Stated } from "../logic/premise";
import {
  chainChanged,
  deleteRequest,
  folderRequest,
  loadRequest,
  passageOf,
  passedOn,
  renameRequest,
  saveRequest,
  type Heirs,
  type Passage,
  type PresetAim,
} from "../logic/presets";
import { doneTexts } from "../logic/presetSteps";
import { whyNot } from "../logic/refusal";
import type { AsideRequest, DocumentRequest } from "../logic/request";
import type { View } from "../types";
import { usePresetList, type PresetListing } from "./usePresetList";

/** 直前の操作の結果。`bad` なら、通らなかった理由。 */
export interface PresetNews {
  bad: boolean;
  texts: string[];
}

/** プリセットとライブラリの操作。どれも依頼 1 つ。`seen` は、押したときに見ていた表示。 */
export interface PresetActions extends PresetListing {
  news: PresetNews | null;
  /** 直前の結果を、これにする (null なら片づける)。 */
  tell: (news: PresetNews | null) => void;
  /** 当てている途中のものがあるか。 */
  loading: boolean;
  /** 当てて入れ替わったデバイスの行き先。 */
  heirs: Heirs;
  load: (seen: View, name: string, aim: PresetAim) => void;
  /** 保存する。`overwrite` は、置き換えると確かめたあとだけ。 */
  save: (seen: View, name: string, overwrite: boolean, aim: PresetAim) => void;
  rename: (seen: View, from: string, to: string) => void;
  remove: (seen: View, name: string) => void;
  /** ライブラリのフォルダを、選んでもらう・既定に戻す。 */
  choose: (seen: View) => void;
  reset: (seen: View) => void;
}

interface Wiring {
  /** アプリのいまの状態を読む。 */
  read: () => Promise<View | null>;
  /** 文書の依頼を、ほかの操作と同じ列で送り、終わりまで待って、結果を下の帯に出す。 */
  sendFile: (current: View, request: Stated | null) => Promise<Delivery>;
  /** 文書の外の依頼を、同じ列で送り、仕事になったら終わりまで待って、結果を下の帯に出す。 */
  send: (build: () => AsideRequest, quiet: boolean) => Promise<Delivery>;
  /** 送らなかった理由を、下の帯に出す: 文書が替わると、欄は閉じている。 */
  failed: (error: string) => void;
  /** 画面の外がライブラリを変えた回数。 */
  shelved: number;
}

type Build = (now: View) => DocumentRequest | string;

/** 送る直前の状態を読み、押したときの文書のままかを確かめてから送る。返すのは、送る直前と終わったあとの表示か、通らなかった理由。 */
async function attempt(
  { read, sendFile, failed }: Pick<Wiring, "read" | "sendFile" | "failed">,
  seen: View,
  build: Build,
): Promise<{ now: View; view: View } | { why: string; sent: boolean }> {
  const unsent = (why: string) => {
    failed(why);
    return { why, sent: false };
  };
  const now = await read();
  if (now === null) return unsent("アプリの状態を読めませんでした。もう 1 度実行してください");
  const request = build(now);
  if (typeof request === "string") return unsent(request);
  const why = objection(request, seen, now);
  if (why !== null) return unsent(why);
  const delivery = await sendFile(now, stated(request, seen, now));
  return delivery.sent && delivery.outcome.ok
    ? { now, view: delivery.outcome.view }
    : { why: whyNot(delivery), sent: true };
}

/** 押した順に、1 つずつ進める列。 */
function useQueue(failed: (error: unknown) => void): (work: () => Promise<void>) => void {
  const line = useRef<Promise<unknown>>(Promise.resolve());
  return useCallback(
    (work) => {
      line.current = line.current.then(work).catch(failed);
    },
    [failed],
  );
}

/**
 * プリセットの一覧と操作。`wiring` の関数は、作り直されないものであること (useCallback)。
 *
 * アプリの仕事は 1 度に 1 つなので、ここからの依頼も、前のものが終わるのを待って 1 つずつ送る: 続けて押したプリセットは、断られずに、
 * 押した順に当たる (Undo も 1 つずつ)。
 */
export function usePresets({ read, sendFile, send, failed, shelved }: Wiring): PresetActions {
  const [news, tell] = useState<PresetNews | null>(null);
  const [loads, setLoads] = useState(0);
  const [heirs, setHeirs] = useState<Heirs>(new Map());
  /** 列の中から見る、いちばん新しい行き先 (描き直しを待たない)。 */
  const latest = useRef<Heirs>(heirs);
  /** 自分が当てて、チェーンが替わったこと (古い順)。 */
  const passages = useRef<readonly Passage[]>([]);
  const broken = useCallback((error: unknown) => {
    tell({ bad: true, texts: [String(error)] });
  }, []);
  const queue = useQueue(broken);
  const listing = usePresetList({ queue, send, shelved });
  const { reread, watch } = listing;

  const actions = useMemo(() => {
    const act = async (seen: View, build: Build) => {
      const done = await attempt({ read, sendFile, failed }, seen, build);
      if ("why" in done) {
        tell({ bad: true, texts: [done.why] });
        return done;
      }
      const did = done.view.presets?.done;
      tell(did === undefined ? null : { bad: false, texts: doneTexts(did) });
      return done;
    };
    /** ライブラリを変える。送ったら、通らなくても、一覧は替わっているかもしれない。 */
    const shelve = (seen: View, build: Build) => {
      queue(async () => {
        const done = await act(seen, build);
        if (!("why" in done) || done.sent) reread(true);
      });
    };
    /** 当てる先か保存するものが、押したときに見ていたまま (か、そのあと自分が当てたとおり) のときだけの、依頼。 */
    const unmoved = (seen: View, aim: PresetAim, build: Build): Build => {
      const already = passages.current.length;
      return (now) => {
        const request = build(now);
        if (typeof request === "string") return request;
        return chainChanged(aim, { seen, now }, passages.current.slice(already), latest.current) ?? request;
      };
    };
    const load = (seen: View, name: string, aim: PresetAim) => {
      const build = unmoved(seen, aim, (now) => loadRequest(name, aim, now, latest.current));
      setLoads((count) => count + 1);
      queue(async () => {
        try {
          const done = await act(seen, build);
          if (!("why" in done)) {
            latest.current = passedOn(latest.current, aim, done);
            passages.current = [...passages.current, passageOf(aim, done)];
          }
          setHeirs(latest.current);
        } finally {
          setLoads((count) => count - 1);
        }
      });
    };
    const choose = async (seen: View) => {
      const folder = await pickFolder();
      if (folder !== null) shelve(seen, (now) => folderRequest(folder, now));
    };
    return {
      load,
      save: (seen: View, name: string, overwrite: boolean, aim: PresetAim) => {
        shelve(
          seen,
          unmoved(seen, aim, (now) => saveRequest(name, overwrite, aim, now, latest.current)),
        );
      },
      rename: (seen: View, from: string, to: string) => {
        shelve(seen, (now) => renameRequest(from, to, now));
      },
      remove: (seen: View, name: string) => {
        shelve(seen, (now) => deleteRequest(name, now));
      },
      choose: (seen: View) => {
        choose(seen).catch(broken);
      },
      reset: (seen: View) => {
        shelve(seen, (now) => folderRequest(null, now));
      },
    };
  }, [read, sendFile, queue, reread, failed, broken]);

  // 欄を開き直したら、前の結果は残さない。
  const begin = useCallback(() => {
    tell(null);
    return watch();
  }, [watch]);
  return { ...listing, watch: begin, ...actions, news, tell, loading: loads > 0, heirs };
}
