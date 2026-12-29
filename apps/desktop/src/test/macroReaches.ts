// アプリの答えの表 (マクロの位置ごとの、先の値) と、画面の式の答えを並べる。答え合わせだけに使い、アプリには入れない。
import { MACRO_REACHES } from "../bindings/MACRO_REACHES";
import { reached } from "../logic/macroKnobs";

/** 1 行に、先 1 つの範囲 1 つ。値は、アプリが持つ 32-bit の数。 */
export const REACHES = MACRO_REACHES.map(({ target, points }) => ({
  target,
  app: points.map(([, value]) => Math.fround(value)),
  window: points.map(([share]) => Math.fround(reached(target, share))),
}));
