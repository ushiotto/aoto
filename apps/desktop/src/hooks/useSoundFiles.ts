import type { Job } from "../types";
import { useAssets, type AssetActions } from "./useAssets";
import type { DocumentSession } from "./useDocumentSession";
import { useTableCuts, type TableCuts } from "./useTableCuts";

/** 音声ファイルの操作と、音から表を切ること。 */
export interface SoundFiles extends AssetActions {
  tables: TableTools;
}

/** 音から表を切る欄に渡すもの: 操作と、いま進んでいる仕事。 */
export interface TableTools extends TableCuts {
  job: Job | null;
}

interface Wiring
  extends Pick<DocumentSession, "read" | "send" | "sendFile">, Omit<Parameters<typeof useAssets>[0], "read" | "send"> {
  job: Job | null;
}

/** `wiring` の関数は、作り直されないものであること (useCallback)。 */
export function useSoundFiles({ read, send, sendFile, job, ...rest }: Wiring): SoundFiles {
  const assets = useAssets({ read, send: sendFile, ...rest });
  const cuts = useTableCuts({ read, send, sendFile });
  return { ...assets, tables: { ...cuts, job } };
}
