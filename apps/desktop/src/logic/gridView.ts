// マス目 (トラックとシーンの列) に渡す表示。DOM に依存しない。
import type { View } from "../types";
import { isEven } from "./even";

/**
 * マス目に渡す表示: 開いているクリップの中身を抜いたもの。中身が届いただけの表示は、マス目には同じもの ({@link sameGrid})。
 * 抜いてあるので、マス目の部品が中身を当てにしても、古い中身を見せることはない (いつも無い)。
 */
export function gridView(view: View): View {
  const { open: _, ...project } = view.project;
  return { ...view, project };
}

/** マス目に、新しいことが無いか。 */
export const sameGrid = (one: View, other: View): boolean =>
  isEven(one, other, "project") && isEven(one.project, other.project);
