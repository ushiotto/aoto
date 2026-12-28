import { useEffect, useEffectEvent, useRef, type RefObject } from "react";
import type { WheelMove } from "../logic/window";

interface Zoomable<Seen> {
  /** ホイールとピンチを聞く要素。 */
  stage: RefObject<HTMLElement | null>;
  /** 見ている範囲と同じ幅の場所 (画面の px)。まだ無ければ null。 */
  inside: () => { left: number; width: number } | null;
  /** ホイールの動きを、範囲の動きにする。使わないなら null: 欄がスクロールする。 */
  wheel: (move: WheelMove, share: number, width: number) => ((seen: Seen) => Seen) | null;
  /** 幅を `factor` 倍にする。 */
  zoom: (factor: number, share: number) => (seen: Seen) => Seen;
  change: (next: (seen: Seen) => Seen) => void;
}

/** WebKit は、ピンチを、広げた倍率 (始めを 1 とする) の付いた知らせで届ける。 */
const spreadOf = (e: Event): number => ("scale" in e && typeof e.scale === "number" && e.scale > 0 ? e.scale : 1);
const xOf = (e: Event): number => ("clientX" in e && typeof e.clientX === "number" ? e.clientX : 0);

/** 見ている範囲を、ホイールとピンチで動かす (波形と、曲の画面)。 */
export function useZoomGestures<Seen>({ stage, inside, wheel, zoom, change }: Zoomable<Seen>): void {
  /** ピンチの途中なら、いまの倍率。 */
  const spread = useRef<number | null>(null);
  const boxAt = (x: number) => {
    const { left, width } = inside() ?? { left: 0, width: 0 };
    return { width, share: width > 0 ? Math.max(0, Math.min(1, (x - left) / width)) : 0.5 };
  };
  const turn = useEffectEvent((e: WheelEvent) => {
    const { width, share } = boxAt(e.clientX);
    const next = wheel(e, share, width);
    if (next === null) return;
    // 欄もページも、動かさず、拡大しない。
    e.preventDefault();
    // 1 回のピンチが、Ctrl を押したホイールとしても届くことがある。2 度は拡大しない。
    if (e.ctrlKey && spread.current !== null) return;
    change(next);
  });
  const pinch = useEffectEvent((e: Event) => {
    e.preventDefault();
    const before = e.type === "gesturestart" ? 1 : (spread.current ?? spreadOf(e));
    spread.current = spreadOf(e);
    change(zoom(before / spreadOf(e), boxAt(xOf(e)).share));
  });
  const settle = useEffectEvent(() => {
    spread.current = null;
  });
  useEffect(() => {
    const element = stage.current;
    element?.addEventListener("wheel", turn, { passive: false });
    element?.addEventListener("gesturestart", pinch);
    element?.addEventListener("gesturechange", pinch);
    // 指が外で離れても、終わりを聞く。窓を離れると、終わりは届かないことがある。
    window.addEventListener("gestureend", settle);
    window.addEventListener("blur", settle);
    return () => {
      element?.removeEventListener("wheel", turn);
      element?.removeEventListener("gesturestart", pinch);
      element?.removeEventListener("gesturechange", pinch);
      window.removeEventListener("gestureend", settle);
      window.removeEventListener("blur", settle);
    };
  }, [stage]);
}
