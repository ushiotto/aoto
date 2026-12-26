import { useId, useRef, useState, type ReactNode } from "react";
import { useKeyTarget } from "../hooks/useKeyTarget";
import type { Action } from "../logic/action";
import { formatCountIn, formatLevel, stepClickLevel, stepCountIn, toggleClick } from "../logic/transport";
import type { Metronome } from "../types";
import { OpButton } from "./OpButton";
import { Stepper } from "./Stepper";

interface Props {
  metronome: Metronome;
  run: (action: Action) => void;
  /** 帯の、このうしろに並ぶもの。設定の欄を開いているあいだは、欄がその場所を使う (最小の窓では、両方は並ばない)。 */
  children: ReactNode;
}

/** メトロノームの入・切と、その設定 (カウントインの小節数、音量) の欄を開くボタン。 */
export function ClickControls({ metronome, run, children }: Props) {
  const [open, setOpen] = useState(false);
  const panel = useId();
  const opener = useRef<HTMLButtonElement>(null);
  /** 欄を閉じる。フォーカスが欄の中にあったら、開いたボタンへ戻す (欄と一緒に消えて、行き先を失わないように)。 */
  const close = () => {
    const inside = document.activeElement?.closest(".click-panel") ?? null;
    if (inside !== null) opener.current?.focus();
    setOpen(false);
  };
  return (
    <>
      <OpButton
        operation="metronome_toggle"
        className={metronome.enabled ? "on" : undefined}
        aria-label="メトロノーム"
        aria-pressed={metronome.enabled}
        title="拍の音を鳴らす。マスターのデバイスとメーターのあとで足す (リミッターの天井は、拍の音には効かない)"
        onClick={() => {
          run(toggleClick);
        }}
      >
        Click
      </OpButton>
      <OpButton
        ref={opener}
        operation="click_open"
        className="click-open"
        aria-label="メトロノームの設定"
        aria-expanded={open}
        aria-controls={open ? panel : undefined}
        title={open ? "メトロノームの設定を閉じる (Esc)" : "メトロノームの音量と、カウントインの小節数"}
        onClick={() => {
          if (open) close();
          else setOpen(true);
        }}
      >
        …
      </OpButton>
      {open ? <ClickPanel id={panel} metronome={metronome} run={run} close={close} /> : children}
    </>
  );
}

interface PanelProps extends Pick<Props, "metronome" | "run"> {
  id: string;
  close: () => void;
}

function ClickPanel({ id, metronome, run, close }: PanelProps) {
  // 「やめる」(Escape) で、欄を閉じる。
  const target = useKeyTarget({ cancel: close });
  return (
    <section id={id} className="click-panel" aria-label="メトロノームの設定" {...target}>
      <Stepper
        operation="count_in"
        name="Count"
        label="カウントインの小節数"
        value={formatCountIn(metronome.count_in_bars)}
        onStep={(direction) => {
          run(stepCountIn(direction));
        }}
      />
      <Stepper
        operation="metronome_level"
        name="Vol"
        label="メトロノームの音量"
        value={formatLevel(metronome.level_db)}
        hot={metronome.level_db > 0}
        onStep={(direction) => {
          run(stepClickLevel(direction));
        }}
      />
    </section>
  );
}
