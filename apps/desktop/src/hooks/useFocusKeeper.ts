import { useEffect } from "react";
import { AREA_ATTRIBUTE } from "../logic/keyFocus";

/** フォーカスのあった場所: 内側から、入っていた要素と、その中の何番めにいたか。 */
interface Place {
  /** どのキーの効く場所 (src/logic/keyFocus.ts の `keyArea`) だったか。文字を打つ欄では、その場所のキーは効かないので null。 */
  area: string | null;
  path: readonly { parent: Element; at: number }[];
}

const areaOf = (element: Element) => element.closest(`[${AREA_ATTRIBUTE}]`)?.getAttribute(AREA_ATTRIBUTE) ?? null;
const REGIONS = 'section, main, header, [role="alertdialog"]';

export function placeOf(element: Element): Place {
  const path: { parent: Element; at: number }[] = [];
  for (let at = element; at.parentElement !== null; at = at.parentElement)
    path.push({ parent: at.parentElement, at: Array.from(at.parentElement.children).indexOf(at) });
  return { area: element.matches("input, textarea") ? null : areaOf(element), path };
}

/**
 * `place` にあったものが消えたあと、フォーカスを継ぐ区画。残っているいちばん内側から順に、同じ場所に入れ替わった区画、それを囲む区画、
 * その前、そのうしろを探す。
 *
 * 渡すのは区画だけ。ボタンやつまみには渡さない: 消えたものに向けて打った次のキー (Enter、矢印) が、選んでもいないものを動かす。
 * 別のキーの効く場所にも渡さない: ノートやデバイスに向けて打った次の Delete が、マス目で選んでいるクリップを消す。どこにいても効くキー
 * (Space、選んだクリップを起動する Enter など) は、フォーカスがどこにも無いときと同じに効く。
 */
export function heirOf({ area, path }: Place): HTMLElement | null {
  const takes = (region: Element) =>
    region.matches(REGIONS) && region.closest("[inert]") === null && [null, area].includes(areaOf(region));
  const regionIn = (element: Element | undefined) =>
    element && [element, ...element.querySelectorAll(REGIONS)].find((one) => takes(one));
  for (const { parent, at } of path) {
    if (!parent.isConnected) continue;
    const children = Array.from(parent.children);
    const around = [...children.slice(0, at).toReversed(), ...children.slice(at + 1)];
    const heir =
      regionIn(children[at]) ??
      (takes(parent) ? parent : undefined) ??
      around.map((one) => regionIn(one)).find((one) => one !== undefined);
    if (heir instanceof HTMLElement) return heir;
  }
  return null;
}

/** 継いだ区画の印。使う人が選んだ行き先ではないので、はじめは枠を描かない (`quiet`)。キーを押したら描く (`shown`。src/styles/session.css)。 */
const KEPT = "data-focus-kept";
/** 継ぐあいだだけ、フォーカスを受け取れるようにした区画。 */
const borrowed = new WeakSet<Element>();

/** 区画にフォーカスを置く。Tab で通る場所は増やさない。 */
export function focusRegion(region: HTMLElement | null): void {
  if (region === null) return;
  if (!region.hasAttribute("tabindex")) {
    region.tabIndex = -1;
    borrowed.add(region);
  }
  region.setAttribute(KEPT, "quiet");
  region.focus({ preventScroll: true });
}

/** キーを押した: 継いだ区画にフォーカスがあれば、どこにいるかを見せる。 */
export function showKeptFocus(): void {
  document.querySelector(`[${KEPT}]`)?.setAttribute(KEPT, "shown");
}

/** フォーカスが区画から出たら、元に戻す。 */
function returnRegions(): void {
  for (const region of document.querySelectorAll(`[${KEPT}]`)) {
    if (region === document.activeElement) continue;
    region.removeAttribute(KEPT);
    if (borrowed.delete(region)) region.removeAttribute("tabindex");
  }
}

/**
 * フォーカスのあった要素が消えても (欄が閉じた、CLI が消した、Undo した、押せなくなった)、フォーカスを行き場のないままにしない。
 * 画面全体で 1 つ。自分で閉じたものは、部品が、もとの場所へ戻す (useLanding / usePanel)。使う人が何もないところを押して外したときは、
 * 動かさない。
 */
export function useFocusKeeper(): void {
  useEffect(() => {
    let last: { element: Element; place: Place } | null = null;
    const remember = () => {
      returnRegions();
      const element = document.activeElement;
      last = element === null || element === document.body ? null : { element, place: placeOf(element) };
    };
    // 窓がうしろに回っただけなら、フォーカスは要素に残っている。消えた・押せなくなったための focusout なら、覚えておく。
    const leave = ({ target, relatedTarget }: FocusEvent) => {
      if (relatedTarget !== null) return;
      queueMicrotask(() => {
        returnRegions();
        if (target !== last?.element || document.activeElement !== document.body) return;
        if (last.element.isConnected && !last.element.matches(":disabled")) last = null;
      });
    };
    const mend = () => {
      if (last === null || (last.element.isConnected && !last.element.matches(":disabled"))) return;
      const now = document.activeElement;
      if (now === null || now === document.body || now === last.element) focusRegion(heirOf(last.place));
    };
    const observer = new MutationObserver(mend);
    observer.observe(document.body, { childList: true, subtree: true, attributeFilter: ["disabled"] });
    document.addEventListener("focusin", remember);
    document.addEventListener("focusout", leave);
    remember();
    return () => {
      observer.disconnect();
      document.removeEventListener("focusin", remember);
      document.removeEventListener("focusout", leave);
    };
  }, []);
}
