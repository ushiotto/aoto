import { useEffect, useEffectEvent } from "react";
import {
  onExternalChange,
  onJobChanged,
  onJobEnded,
  onOverdubChanged,
  onPerformanceChanged,
  onPlayheadMoved,
  onProtectionChanged,
  onRecordingChanged,
  onSamplesChanged,
  onSoundsSeen,
} from "../api";
import type {
  ExternalChange,
  Job,
  JobChange,
  JobEnd,
  PlayheadChange,
  ProtectionChange,
  Saving,
  SamplesChange,
  SoundsSeen,
  RecordingChange,
} from "../types";
import { useJobWatch } from "./useJobWatch";
import { hearOverdubbed } from "../logic/overdubbed";
import { hearPerformed } from "../logic/performed";
import { useFeed } from "./useFeed";
import type { OverdubFeed } from "./useOverdubbed";
import type { PerformedFeed } from "./usePerformed";

interface Handlers {
  /** いまの状態を読む。 */
  load: () => void;
  /** CLI など、画面の外から来た変更。 */
  onExternal: (change: ExternalChange) => void;
  /** 再生位置の訂正。 */
  onMoved: (change: PlayheadChange) => void;
  /** 依頼なしで、守りの状態が変わった。 */
  onProtection: (change: ProtectionChange) => void;
  /** 進んでいる仕事が変わった。 */
  onJob: (change: JobChange) => void;
  /** 録音が進んだ・終わった。 */
  onRecording: (change: RecordingChange) => void;
  /** 画面が始めた仕事が終わった。 */
  onJobEnd: (end: JobEnd) => void;
  /** サンプラーの音の、読み込みの状態が変わった。 */
  onSamples: (change: SamplesChange) => void;
  /** 「まだ見ている途中」だった音声ファイルの状態が見えた。 */
  onSeen: (change: SoundsSeen) => void;
}

/** 録っているあいだだけ届くものの置き場。 */
export interface Feeds {
  performed: PerformedFeed;
  overdub: OverdubFeed;
}

/** 購読できなかったとき、もう 1 度試すまでの間隔 (ミリ秒)。 */
export const RESUBSCRIBE_MS = 2000;

/**
 * 画面の外から来た変更と、再生位置の訂正を受け取りはじめ、それから今の状態を読む。
 *
 * 順番が大事: 先に読むと、読んでから購読が成り立つまでのあいだに起きた変更は、どこからも届かない
 * (画面は、次の変更が来るまで古いまま)。購読してから読めば、そのあいだの変更は通知で届き、読んだ表示と
 * どちらが新しいかは、通し番号で決まる (src/logic/viewOrder.ts)。
 *
 * 購読できなくても、いまの状態は読み、画面は使える。購読は、できるまで試し続け、できたら読み直す: 諦めると、進んでいる仕事が
 * 画面に出ず、やめられない。`job` (いま出している仕事) の知らせが途絶えたときも、読み直す。
 *
 * 録っている演奏と、重ねて録っているノートの中身だけは、描き直しが画面全体に及ばないよう、返す置き場に入れる。購読したら、その全体も頼む。
 */
export function useViewSync(job: Job | Saving | null, handlers: Handlers): Feeds {
  const performed = useFeed(hearPerformed);
  const overdub = useFeed(hearOverdubbed);
  const load = useEffectEvent(handlers.load);
  useJobWatch(job, handlers.load);
  const onExternal = useEffectEvent(handlers.onExternal);
  const onMoved = useEffectEvent(handlers.onMoved);
  const onProtection = useEffectEvent(handlers.onProtection);
  const onJob = useEffectEvent(handlers.onJob);
  const onRecording = useEffectEvent(handlers.onRecording);
  const onJobEnd = useEffectEvent(handlers.onJobEnd);
  const onSamples = useEffectEvent(handlers.onSamples);
  const onSeen = useEffectEvent(handlers.onSeen);
  useEffect(() => {
    let unmounted = false;
    let retry: ReturnType<typeof setTimeout> | undefined;
    const stops: (() => void)[] = [];
    const subscribe = async (wanted: (() => Promise<() => void>)[]) => {
      const failed: typeof wanted = [];
      const each = async (one: () => Promise<() => void>) => {
        try {
          const stop = await one();
          if (unmounted) stop();
          else stops.push(stop);
        } catch {
          failed.push(one);
        }
      };
      await Promise.all(wanted.map((one) => each(one)));
      if (unmounted) return;
      load();
      performed.want();
      if (failed.length > 0) retry = setTimeout(() => void subscribe(failed), RESUBSCRIBE_MS);
    };
    void subscribe([
      () => onExternalChange(onExternal),
      () => onPlayheadMoved(onMoved),
      () => onProtectionChanged(onProtection),
      () => onJobChanged(onJob),
      () => onRecordingChanged(onRecording),
      () => onPerformanceChanged(performed.hear),
      () => onOverdubChanged(overdub.hear),
      () => onJobEnded(onJobEnd),
      () => onSamplesChanged(onSamples),
      () => onSoundsSeen(onSeen),
    ]);
    return () => {
      unmounted = true;
      clearTimeout(retry);
      for (const stop of stops) stop();
    };
  }, [performed, overdub]);
  return { performed, overdub };
}
