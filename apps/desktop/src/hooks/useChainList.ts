import type { Action } from "../logic/action";
import type { ChainHost } from "../logic/host";
import { useChainDrag, type ChainDragging } from "./useChainDrag";
import { useGuest, type Guests } from "./useGuest";
import { useRemoval, type Removal } from "./useRemoval";

export interface ChainListWork extends Pick<Guests, "guest" | "welcome"> {
  removal: Removal;
  dragging: ChainDragging;
  /** 一覧に付ける。 */
  following: Pick<Guests, "onFocus" | "onBlur">;
}

/** チェーンの一覧に 1 つずつの、途中のもの: 消す前の確認、並べ替えのドラッグ、チェーンを移ったデバイスの迎え方。 */
export function useChainList(host: ChainHost, run: (action: Action) => void): ChainListWork {
  const removal = useRemoval(host, run);
  const { guest, welcome, ...following } = useGuest(host, removal.land);
  return { removal, guest, welcome, following, dragging: useChainDrag(host, run, welcome) };
}
