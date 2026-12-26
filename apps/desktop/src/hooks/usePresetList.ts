import { useCallback, useEffect, useEffectEvent, useRef, useState } from "react";
import type { Line } from "../logic/line";
import type { Delivery } from "../logic/outbox";
import { PRESET_LIST } from "../logic/presets";
import { whyNot } from "../logic/refusal";
import type { AsideRequest } from "../logic/request";
import type { PresetReport } from "../types";

export interface PresetListing {
  /** 読んだ一覧。まだ読めていないか、読めなかったら null。 */
  list: PresetReport | null;
  /** 一覧を読めなかった理由。 */
  unread: string | null;
  /** 一覧を使う欄が出た: 読む。欄が消えたら、返す関数を呼ぶ。 */
  watch: () => () => void;
  /** 一覧を読み直す。`quiet` なら、下の帯の行は、前の操作のまま。 */
  reread: (quiet?: boolean) => void;
}

export interface ListWiring {
  /** 前のものが終わってから始める、操作の列。 */
  line: Line;
  /** 文書の外の依頼を送り、仕事になったら終わりまで待って、結果を下の帯に出す。 */
  send: (build: () => AsideRequest, quiet: boolean) => Promise<Delivery>;
  /** 画面の外がライブラリを変えた回数。 */
  shelved: number;
}

/** プリセットの一覧。使う欄が出ているあいだ、画面の外 (CLI) がライブラリを変えたら読み直す。 */
export function usePresetList({ line, send, shelved }: ListWiring): PresetListing {
  const [list, setList] = useState<PresetReport | null>(null);
  const [unread, setUnread] = useState<string | null>(null);
  const watchers = useRef(0);
  const asked = useRef(false);

  // 待っている読みがあれば、それが、いまより新しい一覧を読む。読みは 1 つずつなので、答えは頼んだ順に届く。
  const reread = useCallback(
    (quiet = false) => {
      if (asked.current) return;
      asked.current = true;
      line.read(async () => {
        asked.current = false;
        const delivery = await send(() => PRESET_LIST, quiet);
        const report = delivery.sent && delivery.outcome.ok ? delivery.outcome.view.presets : undefined;
        const missing = report?.presets === undefined;
        setList(missing ? null : report);
        setUnread(missing ? whyNot(delivery) : null);
      });
    },
    [line, send],
  );

  const watch = useCallback(() => {
    watchers.current += 1;
    // まだ終わっていない操作の結果を、下の帯から消さない。
    reread(line.pending() > 0);
    return () => {
      watchers.current -= 1;
    };
  }, [reread, line]);

  const outside = useEffectEvent(() => {
    if (watchers.current > 0) reread(true);
  });
  useEffect(() => {
    if (shelved > 0) outside();
  }, [shelved]);
  return { list, unread, watch, reread };
}
