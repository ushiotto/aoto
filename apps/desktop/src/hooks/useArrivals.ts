import { padLanding, sourceLanding, type Arrival } from "../logic/foundDrag";
import type { PadLanding } from "../logic/foundPads";
import type { SourceLanding } from "../logic/foundSource";
import type { View } from "../types";
import { useFileDrop } from "./useFileDrop";
import { useFoundDrag, type FoundGrip } from "./useFoundDrag";
import type { Session } from "./useSession";

interface Arrivals {
  /** 運んでいる音の、いまの行き先。 */
  arrival: Arrival | null;
  /** その下の、ドラムのパッドのマス。 */
  landing: PadLanding | null;
  /** その下の、デバイスの欄に開いている音源の中身。 */
  sourced: SourceLanding | null;
  /** Finder から来ているファイルをどうするか。来ていなければ null。 */
  note: string | null;
  grip: FoundGrip;
}

/** 音の来かた 2 つ: 一覧から運ぶ、見つけた音と、Finder から来るファイル。行き先の見せ方は、同じ。 */
export function useArrivals(session: Session, view: View): Arrivals {
  const { arrival: found, grip } = useFoundDrag(session, view);
  const dropping = useFileDrop(session, view);
  const arrival = found ?? dropping;
  return { arrival, landing: padLanding(arrival), sourced: sourceLanding(found), note: dropping?.words ?? null, grip };
}
