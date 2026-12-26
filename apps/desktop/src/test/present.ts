/** あるはずのもの。無ければ、テストの組み立ての間違い。 */
export function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("not there");
  return value;
}
