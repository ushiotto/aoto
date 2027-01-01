import { useKeyNames } from "../hooks/useKeys";
import type { SendAside } from "../hooks/useMidi";
import { listenRequest, monitorText, qualityText } from "../logic/monitor";
import type { AudioStatus, View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  status: AudioStatus | null;
  send: SendAside;
}

/**
 * モニターの帯: 入力の音を聞くことにしてあるトラックがあるとき、聞き始める・やめるボタンと、いまの状態を出す。開いただけの曲が
 * マイクをスピーカーに出すことはないので、聞くには、いつもここを押す。
 */
export function MonitorBar({ view, status, send }: Props) {
  const { tooltipOf } = useKeyNames();
  const text = monitorText(view.project, status);
  if (text === null || status === null) return null;
  const { monitoring } = status;
  const quality = qualityText(monitoring);
  const { title, detail, listen, look } = text;
  return (
    <section className={`recording-bar ${look}`} aria-label="入力を聞く">
      <output className="recording-said">
        <span className="recording-title">{title}</span>
        <span className="recording-notes">{detail}</span>
      </output>
      {quality !== "" && <span>{quality}</span>}
      <OpButton
        operation="monitor_listen"
        title={tooltipOf("monitor_listen")}
        onClick={() => {
          void send(() => listenRequest(view, monitoring, listen));
        }}
      >
        {listen ? "入力を聞く" : "聞くのをやめる"}
      </OpButton>
    </section>
  );
}
