import { useEffect, useEffectEvent, useMemo, useRef, type RefObject } from "react";
import { wheelChange } from "../logic/waveWheel";
import { revealing, wholeOf, zoomed, type WaveWindow } from "../logic/waveWindow";
import { useBound } from "./useBound";
import { useFollowedChoice } from "./useFollowed";
import { useKeyTarget } from "./useKeyTarget";

type Change = (seen: WaveWindow) => WaveWindow;

/** どの音 (中身の指紋) を見ているか。 */
interface Sight {
  sha256: string;
  frames: number;
}

/**
 * 波形の見ている範囲。画面だけの状態で、音が替わったら、全体に戻る。クリップの中の値を変えても、そのまま
 * (クリップが替わると、欄ごと作り直される)。
 */
export function useWaveWindow({ sha256, frames }: Sight): [WaveWindow, (change: Change) => void] {
  const [held, setHeld] = useBound<Sight & { seen: WaveWindow }>((was) =>
    was.sha256 === sha256 && was.frames === frames ? was : null,
  );
  const whole = useMemo(() => wholeOf(frames), [frames]);
  return [
    held?.seen ?? whole,
    (change) => {
      setHeld((was) => ({ sha256, frames, seen: change(was?.seen ?? whole) }));
    },
  ];
}

export interface WaveHand {
  seen: WaveWindow;
  /** 波形と、その上の帯を囲む要素に付ける: 幅が、見ている範囲と同じもの。 */
  stage: RefObject<HTMLDivElement | null>;
  zoomIn: () => void;
  zoomOut: () => void;
  whole: () => void;
  /** 場所 (フレーム) が見えるように動かす。 */
  reveal: (frame: number) => void;
  /** 拡大のキーを引き受ける属性。 */
  target: ReturnType<typeof useKeyTarget>;
}

/** WebKit は、ピンチを、広げた倍率 (始めを 1 とする) の付いた知らせで届ける。 */
const spreadOf = (e: Event): number => ("scale" in e && typeof e.scale === "number" && e.scale > 0 ? e.scale : 1);
const xOf = (e: Event): number => ("clientX" in e && typeof e.clientX === "number" ? e.clientX : 0);

/** 左右の余白 (両端のハンドルの場所) を除いた、波形の場所と幅。 */
export function insideOf(element: Element): { left: number; width: number } {
  const { left, width } = element.getBoundingClientRect();
  const { paddingLeft, paddingRight } = getComputedStyle(element);
  // 計算済みの余白は、いつも px。無ければ空の文字。
  const [before, after] = [Number(paddingLeft.replace("px", "")), Number(paddingRight.replace("px", ""))];
  return { left: left + before, width: width - before - after };
}

/**
 * 見ている範囲を、ホイール・ピンチ・ボタン・キーで動かす。`frozen` (ドラッグのあいだ) なら、動かさない。選んでいるマーカーの場所 `chosen` が
 * 替わったら、そこが見えるようにする。
 */
export function useWaveHand(
  seen: WaveWindow,
  move: (change: Change) => void,
  frozen: boolean,
  chosen: number | null,
): WaveHand {
  const stage = useRef<HTMLDivElement>(null);
  /** ピンチの途中なら、いまの倍率。 */
  const spread = useRef<number | null>(null);
  const change = (next: Change) => {
    if (!frozen) move(next);
  };
  const boxAt = (x: number) => {
    const { left, width } = stage.current ? insideOf(stage.current) : { left: 0, width: 0 };
    return { width, share: width > 0 ? Math.max(0, Math.min(1, (x - left) / width)) : 0.5 };
  };
  const turn = useEffectEvent((e: WheelEvent) => {
    const { width, share } = boxAt(e.clientX);
    const next = wheelChange(e, share, width);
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
    const { share } = boxAt(xOf(e));
    change((now) => zoomed(now, before / spreadOf(e), share));
  });
  const settle = useEffectEvent(() => {
    spread.current = null;
  });
  useEffect(() => {
    const element = stage.current;
    element?.addEventListener("wheel", turn, { passive: false });
    element?.addEventListener("gesturestart", pinch);
    element?.addEventListener("gesturechange", pinch);
    // 指が波形の外で離れても、終わりを聞く。窓を離れると、終わりは届かないことがある。
    window.addEventListener("gestureend", settle);
    window.addEventListener("blur", settle);
    return () => {
      element?.removeEventListener("wheel", turn);
      element?.removeEventListener("gesturestart", pinch);
      element?.removeEventListener("gesturechange", pinch);
      window.removeEventListener("gestureend", settle);
      window.removeEventListener("blur", settle);
    };
  }, []);
  const zoomIn = () => {
    change((now) => zoomed(now, 0.5, 0.5));
  };
  const zoomOut = () => {
    change((now) => zoomed(now, 2, 0.5));
  };
  const whole = () => {
    change(({ frames }) => wholeOf(frames));
  };
  const reveal = (frame: number) => {
    change((now) => revealing(now, frame));
  };
  useFollowedChoice(chosen, reveal);
  return {
    seen,
    stage,
    zoomIn,
    zoomOut,
    whole,
    reveal,
    target: useKeyTarget({ zoom_in: zoomIn, zoom_out: zoomOut, zoom_whole: whole }),
  };
}
