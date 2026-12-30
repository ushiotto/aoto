import { useState, type RefObject } from "react";
import type { SoundClip } from "../logic/clips";
import { outlineOf } from "../logic/sampleState";
import { sliceAt, type Ruled, type SliceLines } from "../logic/sliceLines";
import { byStart, canSlice, fadesInWay } from "../logic/sliceRequests";
import type { Asset, Track, View } from "../types";
import { useKeyTarget } from "./useKeyTarget";
import { useLanding } from "./useLanding";
import { useSliceHear } from "./useSliceHear";
import { CHANGED, type SliceActions } from "./useSlices";

export type { SliceActions } from "./useSlices";

export interface Slicing {
  open: boolean;
  /** 開けないわけ。開けるなら null。 */
  why: string | null;
  toggle: () => void;
  /** クリップの欄に付ける: 閉じたら、フォーカスを、開いたボタンに戻す。 */
  root: RefObject<HTMLElement | null>;
  /** いまの線。まだ引いていないか、段を閉じていれば null。 */
  held: SliceLines | null;
  keep: SliceActions["keep"];
  /** 音を読み込んであって、打音の頭が分かるか。 */
  hits: boolean;
  /** フェードがあって、切れないわけ。なければ null。 */
  fades: string | null;
  /** 線を引き直す。 */
  rule: (by: Ruled) => void;
  cut: () => void;
  /** `index` の線から次までを聞く。鳴らせないわけは `silent`。 */
  hear: (index: number | null) => void;
  silent: string | null;
  /** できなかったわけ・止まったわけ・線を外したこと。無ければ null。 */
  said: string | null;
}

interface Props {
  view: View;
  track: Track;
  clip: SoundClip;
  asset: Asset;
  slices: SliceActions;
}

const UNRULED = "打音か拍ごとで、切れ目を引く";
const PLACED = "曲に置いたクリップは切れない (スロットのクリップで切る)";

/** 開いているオーディオクリップの、切り分ける段: 開け閉め、線を引く、切る、聞く。切るまで、プロジェクトは変わらない。 */
export function useSlicing({ view, track, clip, asset, slices }: Props): Slicing {
  const [open, setOpen] = useState(false);
  /** 引けなかったか、切れなかったわけ。 */
  const [problem, setProblem] = useState<string | null>(null);
  /** 尋ねているか、切っているところ。 */
  const [busy, setBusy] = useState(false);
  const { root, land } = useLanding<HTMLElement, null>((face) => face.querySelector<HTMLElement>(".slice-door"));
  const held = slices.held.get(clip.id) ?? null;
  const hearing = useSliceHear(slices.sound, view, clip.id, asset, open);
  const hits = outlineOf(view, asset).ready;
  const fades = fadesInWay(clip);
  /** 開いたときにフェードがあって、まだ何も尋ねていない。 */
  const [skipped, setSkipped] = useState(false);

  const working = (work: () => Promise<string | null>) => {
    setSkipped(false);
    setProblem(null);
    setBusy(true);
    work()
      .then(setProblem, (error: unknown) => {
        setProblem(String(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };
  /** 鳴り始めだけを切れ目にして、切れるところを尋ねる: 線は、手で足せる。 */
  const bare = () => slices.ask(view, clip.id, byStart(view, clip, asset));
  const first = async () => {
    const why = hits ? await slices.ask(view, clip.id, { type: "hits" }) : null;
    return hits && why === null ? null : ((await bare()) ?? why);
  };
  const close = () => {
    setOpen(false);
    if (root.current?.contains(document.activeElement) === true) land(null);
  };
  useKeyTarget({ cancel: close }, { active: open });
  const unruled = skipped ? UNRULED : CHANGED;
  const isLost = open && held === null && !busy && problem === null;
  return {
    open,
    why: canSlice(view, clip) ? null : PLACED,
    toggle: () => {
      if (open) {
        close();
        return;
      }
      setOpen(true);
      setProblem(null);
      setSkipped(fades !== null);
      if (held === null && fades === null) working(first);
    },
    root,
    held,
    keep: (lines) => {
      setProblem(null);
      slices.keep(lines);
    },
    hits,
    fades,
    rule: (by) => {
      working(() => slices.ask(view, clip.id, by));
    },
    cut: () => {
      if (held === null || busy || fades !== null) return;
      hearing.stop();
      working(() => slices.cut(held, view, track));
    },
    hear: (index) => {
      const part = held && sliceAt(held, index ?? 0);
      if (part !== null) hearing.play(part);
    },
    silent: hearing.why,
    said: fades ?? problem ?? (isLost ? unruled : hearing.said),
  };
}
