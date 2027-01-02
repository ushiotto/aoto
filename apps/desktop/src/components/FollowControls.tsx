import type { ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { usePanel } from "../hooks/usePanel";
import type { Action } from "../logic/action";
import {
  choiceOf,
  clearFollow,
  deedChoices,
  FOLLOW_UNIT_LABELS,
  FOLLOW_UNITS,
  followWords,
  setFollowAction,
  setFollowOther,
  setFollowUnit,
  stepFollowChance,
  stepFollowCount,
} from "../logic/follow";
import { chanceOf } from "../logic/followDeeds";
import type { ClipTarget } from "../logic/rollDrag";
import type { Clip, Track } from "../types";
import { FollowFields } from "./FollowFields";
import { OpButton } from "./OpButton";

interface Props {
  track: Track;
  clip: Clip;
  target: ClipTarget;
  run: (action: Action) => void;
  /** 帯の、このうしろに並ぶもの。欄を開いているあいだは、欄がその場所を使う (最小の窓では、両方は並ばない)。 */
  children: ReactNode;
}

/** クリップのフォローアクションの欄を開くボタンと、その欄。 */
export function FollowControls({ track, clip, target, run, children }: Props) {
  const { open, id, opener, close, toggle } = usePanel();
  return (
    <>
      <OpButton
        ref={opener}
        operation="follow_open"
        className={clip.launch.follow ? "on" : undefined}
        aria-label="フォローアクション"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        title={followWords(track, clip) || "決めた長さだけ鳴ったあとにすること"}
        onClick={toggle}
      >
        Follow…
      </OpButton>
      {open ? <FollowPanel id={id} track={track} clip={clip} target={target} run={run} close={close} /> : children}
    </>
  );
}

interface PanelProps extends Omit<Props, "children"> {
  id: string;
  close: () => void;
}

function FollowPanel({ id, track, clip, target, run, close }: PanelProps) {
  // 「やめる」(Escape) で、欄を閉じる。
  const keys = useKeyTarget({ cancel: close });
  const { follow } = clip.launch;
  const { options, labels } = deedChoices(track, follow);
  return (
    <section id={id} className="follow-panel launch" aria-label="フォローアクションの設定" {...keys}>
      <FollowFields
        label="フォローアクション"
        operations={{ chance: "follow_chance", count: "follow_count" }}
        value={follow ? { ...follow, a: choiceOf(follow.a), b: choiceOf(follow.b), chance: chanceOf(follow) } : null}
        options={options}
        labels={labels}
        units={FOLLOW_UNITS}
        unitLabels={FOLLOW_UNIT_LABELS}
        onAction={(choice) => {
          run(choice === null ? clearFollow(target) : setFollowAction(target, choice));
        }}
        onOther={(choice) => {
          run(setFollowOther(target, choice));
        }}
        onChance={(direction) => {
          run(stepFollowChance(target, direction));
        }}
        onCount={(direction) => {
          run(stepFollowCount(target, direction));
        }}
        onUnit={(unit) => {
          run(setFollowUnit(target, unit));
        }}
      />
    </section>
  );
}
