import { createContext, useContext } from "react";
import type { PadLanding } from "../logic/foundPads";
import type { SourceLanding } from "../logic/foundSource";

/** 運んでいる音の下にある、ドラムのパッドのマス。運んでいないか、マスの上にいなければ null。 */
export const PadUnder = createContext<PadLanding | null>(null);
export const usePadUnder = (): PadLanding | null => useContext(PadUnder);

/** 同じく、デバイスの欄に開いている音源の中身 (サンプラーかウェーブテーブル)。 */
export const SourceUnder = createContext<SourceLanding | null>(null);
export const useSourceUnder = (): SourceLanding | null => useContext(SourceUnder);
