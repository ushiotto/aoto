// パッドの並びを、画面に渡す形にする。
import type { Pad, Track } from "../types";

/** 番号の付いたパッドの並び。1 枚も無ければ、項目ごと無い。 */
export const padsSent = (pads: Pad[] | Track["pads"]): Pick<Track, "pads"> => {
  const own = Array.isArray(pads) ? { at: 0, list: pads } : pads;
  return own === undefined || own.list?.length === 0 ? {} : { pads: own };
};
