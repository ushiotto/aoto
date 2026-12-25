import { useId, useRef, useState, type ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import {
  actionChoice,
  chanceOf,
  clearFollow,
  deedChoices,
  FOLLOW_UNIT_LABELS,
  FOLLOW_UNITS,
  followWords,
  otherChoice,
  setFollowAction,
  setFollowOther,
  setFollowUnit,
  stepFollowChance,
  stepFollowCount,
} from "../logic/follow";
import type { ClipTarget } from "../logic/rollDrag";
import type { Clip, Track } from "../types";
import { Choice } from "./Choice";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";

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
  const [open, setOpen] = useState(false);
  const panel = useId();
  const opener = useRef<HTMLButtonElement>(null);
  /** 欄を閉じる。フォーカスが欄の中にあったら、開いたボタンへ戻す。 */
  const close = () => {
    const inside = document.activeElement?.closest(".follow-panel") ?? null;
    if (inside !== null) opener.current?.focus();
    setOpen(false);
  };
  return (
    <>
      <OpButton
        ref={opener}
        operation="follow_open"
        className={clip.launch.follow ? "on" : undefined}
        aria-label="フォローアクション"
        aria-expanded={open}
        aria-controls={open ? panel : undefined}
        title={followWords(track, clip) || "決めた長さだけ鳴ったあとにすること"}
        onClick={() => {
          if (open) close();
          else setOpen(true);
        }}
      >
        Follow…
      </OpButton>
      {open ? <FollowPanel id={panel} track={track} clip={clip} target={target} run={run} close={close} /> : children}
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
  const { options, labels } = deedChoices(track);
  const { follow } = clip.launch;
  return (
    <section id={id} className="follow-panel launch" aria-label="フォローアクションの設定" {...keys}>
      <span className="dim">A</span>
      <Choice
        label="フォローアクション A"
        value={actionChoice(follow)}
        options={["none", ...options]}
        labels={{ none: "なし", ...labels }}
        onChange={(choice) => {
          run(choice === "none" ? clearFollow(target) : setFollowAction(target, choice));
        }}
      />
      {follow && (
        <>
          <Stepper
            operation="follow_chance"
            name="割合"
            label="フォローアクション A の割合"
            value={`${chanceOf(follow)}%`}
            onStep={(direction) => {
              run(stepFollowChance(target, direction));
            }}
          />
          <span className="dim">B</span>
          <Choice
            label="フォローアクション B"
            value={otherChoice(follow)}
            options={options}
            labels={labels}
            onChange={(choice) => {
              run(setFollowOther(target, choice));
            }}
          />
          <Stepper
            operation="follow_count"
            name="間隔"
            label="フォローアクションの間隔"
            value={String(follow.count)}
            onStep={(direction) => {
              run(stepFollowCount(target, direction));
            }}
          />
          <Choice
            label="フォローアクションの間隔の単位"
            value={follow.unit}
            options={FOLLOW_UNITS}
            labels={FOLLOW_UNIT_LABELS}
            onChange={(unit) => {
              run(setFollowUnit(target, unit));
            }}
          />
        </>
      )}
    </section>
  );
}
