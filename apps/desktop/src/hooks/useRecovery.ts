import { useEffect, useState } from "react";
import { createRecoveries, type Recoveries, type RecoveryDeps } from "../logic/recovery";
import type { View } from "../types";

/**
 * 前の起動が残した、保存していない作業を選んでもらう手順 (src/logic/recovery.ts)。描かれた表示を手順に伝え、
 * 一覧を出すかは手順が決める (起動したとき、作業の残っているファイルを開いたとき)。
 *
 * `deps` の関数は、作り直されないものであること (useCallback)。
 */
export function useRecovery(view: View | null, deps: RecoveryDeps): Recoveries {
  const [recoveries] = useState(() => createRecoveries(deps));
  useEffect(() => {
    if (view !== null) recoveries.see(view);
  }, [recoveries, view]);
  return recoveries;
}
