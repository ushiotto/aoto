import { createContext, useContext } from "react";

/** 開いている出力のレート (Hz)。開いていなければ null。伸び縮みさせるループの重ね方が、これで変わる。 */
export const OutputRate = createContext<number | null>(null);

export const useOutputRate = (): number | null => useContext(OutputRate);
