// はみ出してスクロールする一覧の役 (jsdom は、並べることもスクロールすることもしない)。
import { vi } from "vitest";

/** `box` の、上の `seen` px だけが見えていて、高さ `row` px の行が並ぶことにする。行は、スクロールしたぶんだけ上へずれる。 */
export function scrollable(box: HTMLElement, { seen, row }: { seen: number; row: number }): void {
  const lines = Array.from(box.children);
  const at = { top: 0 };
  Object.defineProperty(box, "scrollTop", {
    get: () => at.top,
    // 本物と同じく、中身の始まりと終わりより先へは動かない。
    set: (to: number) => {
      at.top = Math.max(0, Math.min(to, lines.length * row - seen));
    },
  });
  vi.spyOn(box, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 100, seen));
  lines.forEach((line, index) => {
    vi.spyOn(line, "getBoundingClientRect").mockImplementation(() => new DOMRect(0, index * row - at.top, 100, row));
  });
}
