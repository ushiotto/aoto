// 描き直すかどうかを決めるための比べ方。スロットの数だけ呼ばれるので、何も作らずに比べる。
const covers = <T extends object>(one: T, other: T, but?: keyof T): boolean => {
  for (const key in one) {
    if (key !== but && !Object.is(one[key], other[key])) return false;
  }
  return true;
};

/** どの項目も同じものか (`but` は比べない)。項目を名前で並べないので、足した項目を比べ忘れない。片方にだけある項目があれば、違う。 */
export const isEven = <T extends object>(one: T, other: T, but?: keyof T): boolean =>
  covers(one, other, but) && covers(other, one, but);
