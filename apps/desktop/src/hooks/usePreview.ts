import { useEffect, useEffectEvent } from "react";
import { seeStatus, NO_AUDIO } from "../logic/audio";
import { foundWhy } from "../logic/foundWhy";
import {
  choosingToggle,
  followToggle,
  askedFor,
  hearingOf,
  isSame,
  leaving,
  levelStep,
  playRequest,
  REST_MS,
  SOUND_STOP,
  whySilent,
  type Asked,
  type Hearing,
} from "../logic/preview";
import type { OutsideRequest } from "../logic/request";
import type { Direction } from "../logic/trackCommands";
import type { AudioStatus, Preview, SoundEntry, View } from "../types";
import { useBound } from "./useBound";
import type { Session } from "./useSession";

type Sound = Pick<SoundEntry, "path" | "seen">;

/** 選んだ音を聞くこと。 */
export interface Previewing extends Hearing {
  /** いま鳴らせないわけ。鳴らせるなら null。 */
  why: string | null;
  /** アプリの、いまの試し聞き。音声の状態を、まだ読めていなければ null。 */
  preview: Preview | null;
  /** 選んでいる音を鳴らす。鳴っていれば、頭から。鳴らせないなら、何もしない。 */
  play: () => void;
  stop: () => void;
  /** 大きさを 1 段動かす。 */
  step: (direction: Direction) => void;
  /** 「選んだら鳴らす」を切り替える。 */
  toggle: () => void;
  /** 「曲に合わせる」を切り替える。 */
  follow: () => void;
  /** `sound` を選んだ。「選んだら鳴らす」が入なら、鳴らす。`resting` なら、選び替えるのが止まってから。 */
  picked: (sound: Sound, resting: boolean) => void;
}

/**
 * 選んだ音を、取り込まずに聞く。鳴るのは、いつも選んでいる音: ほかの音を選ぶか、欄を閉じたら、鳴っていれば止める。
 * `chosen` は、選んでいる音 (使えないものなら null)。
 */
export function usePreview(
  { sound: { send }, audio: { status } }: Pick<Session, "sound" | "audio">,
  chosen: Sound | null,
  view: Pick<View, "recording">,
): Previewing {
  const why = whySilent(status, view);
  const keep = <T extends Sound>(held: T) => (chosen !== null && isSame(held, chosen) ? held : null);
  const [asked, setAsked] = useBound<Asked>(keep);
  /** 矢印で選んだばかりの、これから鳴らす音。 */
  const [due, setDue] = useBound<Sound>(keep);

  /** 音声の状態から作る依頼を、列に入れる。元にするのは、送るときに知っている、いちばん新しい状態。 */
  const ask = (build: (now: AudioStatus) => OutsideRequest | null, quiet?: boolean) => {
    void send((answered) => {
      const known = { ...NO_AUDIO, status };
      const told = answered?.audio?.status;
      const now = (told === undefined ? known : seeStatus(known, told)).status;
      return now === null ? null : build(now);
    }, quiet);
  };

  const preview = status?.preview ?? null;
  /** `sound` を鳴らすと頼む。画面がひとりでに頼むもの (`quiet`) は、0 dB の手前で必ず止める。 */
  const start = async (sound: Sound, quiet: boolean) => {
    if (preview === null || why !== null) return;
    const begun = askedFor(preview, sound, quiet ? null : asked, Date.now());
    setDue(null);
    setAsked(begun);
    const delivery = await send(() => playRequest(sound, begun.over), quiet);
    if (delivery.sent && delivery.outcome.ok) return;
    setAsked((now) => (now === begun ? { ...begun, why: foundWhy(delivery) } : now));
  };

  const onChoosing = preview?.settings.on_choosing === true;

  const rested = useEffectEvent((sound: Sound) => {
    if (onChoosing) void start(sound, true);
  });
  useEffect(() => {
    const timer = due === null ? undefined : setTimeout(rested, REST_MS, due);
    return () => {
      clearTimeout(timer);
    };
  }, [due]);

  const leave = useEffectEvent((path: string) => {
    ask((now) => leaving(now, path), true);
  });
  const path = chosen?.path;
  useEffect(
    () =>
      path === undefined
        ? undefined
        : () => {
            leave(path);
          },
    [path],
  );

  const hearing =
    preview === null || chosen === null ? { going: false, said: null } : hearingOf(preview, chosen, asked);
  return {
    why,
    preview,
    ...hearing,
    play: () => {
      if (chosen !== null) void start(chosen, false);
    },
    stop: () => {
      setDue(null);
      ask(() => SOUND_STOP);
    },
    step: (direction) => {
      // 大きくするなら、「そのまま鳴らす」は、もう 1 度聞く。
      if (direction > 0) setAsked(null);
      ask((now) => levelStep(now, direction));
    },
    toggle: () => {
      ask(choosingToggle);
    },
    follow: () => {
      ask(followToggle);
    },
    picked: (sound, resting) => {
      if (!onChoosing) return;
      if (resting) setDue({ path: sound.path, seen: sound.seen });
      else void start(sound, true);
    },
  };
}
