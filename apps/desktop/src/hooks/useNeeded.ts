import { useEffect } from "react";
import { PAGE } from "../logic/sounds";

/** 見えている行の終わり `to` まで (と、その先の半ページ) を、読んであるようにする。上へ戻れば、続きは頼まれなくなる。 */
export function useNeeded(to: number, need: (rows: number) => void): void {
  useEffect(() => {
    need(to + PAGE / 2);
  }, [to, need]);
}
