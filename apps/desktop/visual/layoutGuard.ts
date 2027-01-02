// 配置の決まりを、描かれた結果 (computed style と要素の位置) で確かめる。画像の比較ではない。
// どの状態・どの窓の大きさでも成り立つこと:
//   1. ページそのものはスクロールしない (あふれた分を持つのは、中のスクロールする領域)。
//   2. 中身が箱からあふれるのは、スクロールする領域か、… で省略する文字 (全文が title にあり、名前なら、はじめの 1 文字は読める) だけ。
//   3. 操作できる部品は、スクロールすれば全体が見える (overflow: hidden で切れない、固定された見出しの下に残らない)。
//      ダイアログが出ているあいだは、ダイアログの部品だけが操作できる (うしろは inert)。
//   4. 操作できる部品どうしが重ならない。
//   5. 何も開いていない下の欄の案内は、1 行に収まる (長い文が欄を高くして、マス目を押し上げない)。
//   6. トラックの帯 (.strip) の上の端は、px の境目にある。半端だと、中の文字の丸めが、その前の配置で変わり、同じ画面が開くたびに違って見える。
import type { Page } from "@playwright/test";
import { CONTROLS } from "./controls";
import { unseenButtons } from "./keyedButtons";

export const LAYOUT_MESSAGE = [
  "配置が崩れている要素があります (下の一覧)。apps/desktop/src/styles/ の CSS を直してください。",
  "  ページがスクロールする: あふれる中身は、スクロールする領域 (.session、.roll) の中に置く。flex の子には `min-width: 0` を書かないと、中身の幅まで広がる。",
  "  あふれている: 長さの決まらない文字 (名前、CLI の行、エラー) には `min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap` (続いた空白を見せるなら `pre`) を書き、全文を title に入れる。",
  "    縮んではいけない部品 (ボタン、番号) には `flex: none` を書く。",
  "  消えている: 同じ行のほかの部品に、幅を残させる (段を分ける、文を短くする)。",
  "  見えない・切れている: 部品を `overflow: hidden` の箱からはみ出させない。固定 (position: sticky) した部品の下をくぐる部品には、",
  "    固定した部品の大きさの `scroll-margin` を付ける (:root の --head-h、--strip-h、--strip-folded-h、--scene-w)。",
  "  スクロールが動く: スクロールする領域に `scroll-padding` を書かない (固定した部品にフォーカスが移っただけで領域が動く)。くぐる側に `scroll-margin` を付ける。",
  "  案内が 1 行に収まらない: 下の欄の案内 (.roll-empty) の文を短くする。",
  "  半端な位置: 帯の上の欄か、下の欄 (.roll) の中の高さに端数がある。文字の行の高さ (line-height) を、倍率ではなく、割り切れる px で書く。",
  "  重なっている: 同じ行の部品に、縮む順 (flex) と最小の幅を決める。窓の最小の大きさ (visual/windows.ts) で収まること。",
  "  キーで押せるボタンが隠れている: キーは、CSS で隠しただけのボタンを見分けずに押す。隠すのではなく、描かない。",
].join("\n");

/** 位置の比較で許す誤差 (px)。小数の位置の丸めのぶん。 */
const SLACK = 1;

// ここから下の 3 つの関数はブラウザの中で動く (page.evaluate)。外の変数は使えないので、道具は関数の中の `dom` に持つ。

/** 決まり 1. と 2.: ページと、中身があふれている箱。 */
function boxProblems(slack: number): string[] {
  const dom = {
    who(element: Element): string {
      const classes = element.classList.length > 0 ? `.${Array.from(element.classList).join(".")}` : "";
      const label = element.getAttribute("aria-label") ?? element.textContent.trim();
      const text = label === "" ? "" : ` "${label.length > 40 ? `${label.slice(0, 40)}…` : label}"`;
      return `<${element.tagName.toLowerCase()}${classes}>${text}`;
    },
    scrolls: (overflow: string) => overflow === "auto" || overflow === "scroll",
  };
  const problems = new Set<string>();

  const hint = document.querySelector(".roll-empty");
  if (hint !== null) {
    const text = document.createRange();
    text.selectNodeContents(hint);
    const lines = new Set(Array.from(text.getClientRects(), ({ top }) => Math.round(top))).size;
    if (lines > 1 || hint.scrollWidth > hint.clientWidth) problems.add(`案内が 1 行に収まらない: ${dom.who(hint)}`);
  }

  const root = document.documentElement;
  if (root.scrollWidth > root.clientWidth)
    problems.add(`ページがスクロールする: 横に ${root.scrollWidth - root.clientWidth}px あふれている`);
  if (root.scrollHeight > root.clientHeight)
    problems.add(`ページがスクロールする: 縦に ${root.scrollHeight - root.clientHeight}px あふれている`);

  for (const element of document.body.querySelectorAll("*")) {
    const style = getComputedStyle(element);
    // <option> は開いたときにだけ描かれる。
    if (style.display === "inline" || element instanceof HTMLOptionElement) continue;
    const overX = element.scrollWidth - element.clientWidth;
    const overY = element.scrollHeight - element.clientHeight;
    if (overX > slack && !dom.scrolls(style.overflowX)) {
      // `pre` も折り返さない (続いた空白をそのまま見せる)。
      const oneLine = style.whiteSpace === "nowrap" || style.whiteSpace === "pre";
      const ellipsis = style.overflowX === "hidden" && style.textOverflow === "ellipsis" && oneLine;
      const full = element.closest("[title]")?.getAttribute("title") ?? "";
      if (!ellipsis) problems.add(`あふれている: ${dom.who(element)} の中身が横に ${overX}px はみ出している`);
      else if (!full.includes(element.textContent.trim()))
        problems.add(`あふれている: ${dom.who(element)} は … で省略されているのに、全文が title に無い`);
      // 補足 (.dim) と CLI の行 (.line) は、狭い窓では、名前と部品に場所を譲る。
      else if (element.clientWidth < 16 && !element.matches(".dim, .line"))
        problems.add(`消えている: ${dom.who(element)} は、省略されて 1 文字も読めない (幅 ${element.clientWidth}px)`);
    }
    if (overY > slack && !dom.scrolls(style.overflowY))
      problems.add(
        `あふれている: ${dom.who(element)} の中身が縦に ${overY}px はみ出している (折り返し、または高さの不足)`,
      );
    // scrollWidth / scrollHeight は右と下しか数えない。中央にそろえた中身は上と左にもはみ出すので、子の位置でも確かめる。
    const box = element.getBoundingClientRect();
    for (const child of element.children) {
      const inner = child.getBoundingClientRect();
      // 描かれていない子 (閉じている <select> の <option> など) に位置は無い。
      if (inner.width === 0 && inner.height === 0) continue;
      const left = box.left + element.clientLeft - inner.left;
      const top = box.top + element.clientTop - inner.top;
      if (left > slack && !dom.scrolls(style.overflowX))
        problems.add(`あふれている: ${dom.who(child)} が ${dom.who(element)} の左に ${left}px はみ出している`);
      if (top > slack && !dom.scrolls(style.overflowY))
        problems.add(
          `あふれている: ${dom.who(child)} が ${dom.who(element)} の上に ${top}px はみ出している (折り返し、または高さの不足)`,
        );
    }
  }
  return Array.from(problems);
}

/** 決まり 3. と 4.: 操作できる部品が見えること、重ならないこと。スクロールの位置は元に戻す。 */
function controlProblems({ selector, slack }: { selector: string; slack: number }): string[] {
  const dom = {
    who(element: Element): string {
      const classes = element.classList.length > 0 ? `.${Array.from(element.classList).join(".")}` : "";
      const label = element.getAttribute("aria-label") ?? element.textContent.trim();
      const text = label === "" ? "" : ` "${label.length > 40 ? `${label.slice(0, 40)}…` : label}"`;
      return `<${element.tagName.toLowerCase()}${classes}>${text}`;
    },
    scrolls: (overflow: string) => overflow === "auto" || overflow === "scroll",
    ancestorsOf(element: Element): Element[] {
      const ancestors: Element[] = [];
      for (let parent = element.parentElement; parent; parent = parent.parentElement) ancestors.push(parent);
      return ancestors;
    },
    /** `element` を `sides` の端に固定している、スクロールする領域。固定されていなければ null。その外の領域は、動いてよい。 */
    holderOf(element: Element, sides: readonly ["left", "right"] | readonly ["top", "bottom"]): Element | null {
      const pin = dom.ancestorsOf(element).find((ancestor) => {
        const style = getComputedStyle(ancestor);
        return style.position === "sticky" && sides.some((side) => style[side] !== "auto");
      });
      const scrollers = pin === undefined ? [] : dom.ancestorsOf(pin);
      const axis = sides[0] === "left" ? "overflowX" : "overflowY";
      return scrollers.find((ancestor) => dom.scrolls(getComputedStyle(ancestor)[axis])) ?? null;
    },
  };
  const problems = new Set<string>();
  // ダイアログの下になって操作できない部品 (inert) は、見ない: 見えなくてよい。
  // 拡大した波形の外にあるハンドル (.away) も見ない: フォーカスを受けると見えるところへ動くことを、tour.spec.ts が確かめる。
  // フォーカスがあるのに見えないままなら、見る (キーが、見えないものを動かす)。
  const controls = Array.from(document.querySelectorAll(selector)).filter(
    (control) => control.closest("[inert]") === null && !control.matches(".wave-handle.away:not(:focus)"),
  );
  const scrolled = Array.from(document.querySelectorAll("*"), (element) => ({
    element,
    left: element.scrollLeft,
    top: element.scrollTop,
  }));

  // 3. 操作できる部品は、スクロールすれば全体が見える。
  for (const control of controls) {
    // 固定された箱 (position: sticky) の中の部品は、固定された向きにはいつも見えている。フォーカスが移っても、その向きには動かないこと。
    const across = dom.holderOf(control, ["left", "right"]);
    const down = dom.holderOf(control, ["top", "bottom"]);
    const before = { left: across?.scrollLeft, top: down?.scrollTop };
    control.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
    if (before.left !== across?.scrollLeft || before.top !== down?.scrollTop)
      problems.add(`スクロールが動く: 固定された ${dom.who(control)} にフォーカスが移ると、スクロールする領域が動く`);
    const box = control.getBoundingClientRect();
    // scrollIntoView は、人には動かせない箱 (overflow: hidden) やページそのものも動かす。動いたなら、そこからはみ出している。
    const pushed = dom.ancestorsOf(control).find((ancestor) => {
      const style = getComputedStyle(ancestor);
      const fixed = ancestor === document.documentElement || !dom.scrolls(style.overflowX);
      const fixedY = ancestor === document.documentElement || !dom.scrolls(style.overflowY);
      return (fixed && ancestor.scrollLeft !== 0) || (fixedY && ancestor.scrollTop !== 0);
    });
    if (pushed) {
      problems.add(
        `切れている: ${dom.who(control)} は <${pushed.tagName.toLowerCase()}> (スクロールできない箱) からはみ出している`,
      );
      pushed.scrollTo(0, 0);
      continue;
    }
    // 四隅と中央の、いちばん手前にあるものがその部品であること (ほかの要素の下に残っていない、箱の外に出ていない)。
    const points = [
      [box.left + slack, box.top + slack],
      [box.right - slack, box.top + slack],
      [box.left + slack, box.bottom - slack],
      [box.right - slack, box.bottom - slack],
      [(box.left + box.right) / 2, (box.top + box.bottom) / 2],
    ] as const;
    const covers = points
      .map(([x, y]) => document.elementFromPoint(x, y))
      .find((top) => top === null || !control.contains(top));
    if (box.width <= 2 * slack || box.height <= 2 * slack)
      problems.add(`見えない: ${dom.who(control)} の大きさが ${box.width}×${box.height}px`);
    else if (covers === null) problems.add(`見えない: ${dom.who(control)} が窓の外にあり、スクロールしても届かない`);
    else if (covers) problems.add(`見えない: ${dom.who(control)} が、スクロールしても ${dom.who(covers)} の下に残る`);
  }
  for (const { element, left, top } of scrolled) element.scrollTo(left, top);

  // 4. 操作できる部品どうしが重ならない。一緒に動くもの (同じスクロールする領域の、同じ固定された箱の中) どうしを比べる。
  //    固定された見出しと、その下をくぐる部品の重なりは 3. が見る。
  const layers = new Map<Element, { control: Element; box: DOMRect }[]>();
  for (const control of controls) {
    const layer =
      dom.ancestorsOf(control).find((ancestor) => {
        const style = getComputedStyle(ancestor);
        return style.position === "sticky" || style.overflowX !== "visible" || style.overflowY !== "visible";
      }) ?? document.body;
    layers.set(layer, [...(layers.get(layer) ?? []), { control, box: control.getBoundingClientRect() }]);
  }
  for (const members of layers.values()) {
    for (const [index, a] of members.entries()) {
      for (const b of members.slice(index + 1)) {
        const overlapX = Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left);
        const overlapY = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top);
        if (overlapX > slack && overlapY > slack)
          problems.add(
            `重なっている: ${dom.who(a.control)} と ${dom.who(b.control)} が ${Math.round(overlapX)}×${Math.round(overlapY)}px`,
          );
      }
    }
  }
  return Array.from(problems);
}

/** 決まり 6.: 帯の上の端。 */
function halfPixels(): string[] {
  return Array.from(document.querySelectorAll(".strip"), (strip) => ({ strip, top: strip.getBoundingClientRect().top }))
    .filter(({ top }) => Math.abs(top - Math.round(top)) > 0.01)
    .map(({ strip, top }) => `半端な位置: 帯 .${Array.from(strip.classList).join(".")} の上の端が ${top}px`);
}

/** 決まりに合わない要素を「どの要素がどうなっているか」の文にして返す。無ければ空。 */
export async function layoutProblems(page: Page): Promise<string[]> {
  return [
    ...(await page.evaluate(boxProblems, SLACK)),
    ...(await page.evaluate(controlProblems, { selector: CONTROLS, slack: SLACK })),
    ...(await page.evaluate(halfPixels)),
    ...(await unseenButtons(page)),
  ];
}
