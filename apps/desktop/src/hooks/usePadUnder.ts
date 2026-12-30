import { createContext, useContext } from "react";
import type { PadLanding } from "../logic/foundPads";

/** 運んでいる音の下にある、ドラムのパッドのマス。運んでいないか、マスの上にいなければ null。 */
export const PadUnder = createContext<PadLanding | null>(null);
export const usePadUnder = (): PadLanding | null => useContext(PadUnder);
