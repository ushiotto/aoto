import type { ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import { usePanel } from "../hooks/usePanel";
import type { Action } from "../logic/action";
import { formatPosition, formatSignature, setPunchRange, togglePunch } from "../logic/transport";
import type { Span, TimeSignature } from "../types";
import { OpButton } from "./OpButton";
import { RangeInputs } from "./TextFields";

interface Props {
  punch: Span;
  signature: TimeSignature;
  run: (action: Action) => void;
  /** 帯の、このうしろに並ぶもの。欄を開いているあいだは、欄がその場所を使う (最小の窓では、両方は並ばない)。 */
  children: ReactNode;
}

/** パンチ (範囲の中だけを録る) の欄を開くボタン。入れてあるあいだは、ボタンの色が変わる。 */
export function PunchControls({ punch, signature, run, children }: Props) {
  const { open, id, opener, close, toggle } = usePanel();
  return (
    <>
      <OpButton
        ref={opener}
        operation="punch_open"
        className={`click-open${punch.enabled ? " on" : ""}`}
        aria-label="パンチの範囲"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        title={`パンチ: 範囲の中だけを録る (いまは${punch.enabled ? "入" : "切"})`}
        onClick={toggle}
      >
        …
      </OpButton>
      {open ? <PunchPanel id={id} punch={punch} signature={signature} run={run} close={close} /> : children}
    </>
  );
}

interface PanelProps extends Omit<Props, "children"> {
  id: string;
  close: () => void;
}

function PunchPanel({ id, punch, signature, run, close }: PanelProps) {
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  const side = (label: string, beats: number) => ({
    label,
    text: formatPosition(beats, signature),
    on: `${beats} ${formatSignature(signature)}`,
  });
  return (
    <section id={id} className="click-panel punch-panel" aria-label="パンチの設定" {...target}>
      <OpButton
        operation="punch_toggle"
        className={punch.enabled ? "on" : undefined}
        aria-pressed={punch.enabled}
        title="範囲の中だけを録る"
        onClick={() => {
          run(togglePunch);
        }}
      >
        Punch
      </OpButton>
      <div className="loop-range">
        <RangeInputs
          sides={{ from: side("パンチの始まり", punch.start), to: side("パンチの終わり", punch.end) }}
          read={setPunchRange}
          run={run}
        />
      </div>
    </section>
  );
}
