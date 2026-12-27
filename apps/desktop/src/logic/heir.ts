// 並んだ部品の 1 つが消えたとき、フォーカスを継ぐ隣。DOM に依存しない。

/** `gone` のうしろの、残っている 1 つめ。なければ、前。どれも残っていなければ null。 */
export function heirIn(before: readonly string[], now: readonly string[], gone: string): string | null {
  const at = before.indexOf(gone);
  const left = (part: string) => now.includes(part);
  return (
    before.slice(at + 1).find((part) => left(part)) ??
    before.slice(0, Math.max(0, at)).findLast((part) => left(part)) ??
    null
  );
}
