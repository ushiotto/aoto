import { useKeyNames } from "../hooks/useKeys";
import type { TakeActions } from "../hooks/useTakes";
import { notingText } from "../logic/noting";
import type { View } from "../types";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  /** 片づけた結果 (録音の名前)。 */
  putAway: readonly string[];
  takes: Pick<TakeActions, "stop" | "putAway">;
}

/** 弾いた音をノートに録る帯: 進んでいるあいだは、弾いた数と、終えるボタン。終わったら、置いたところと数を、片づけるまで出す。 */
export function NotingBar({ view, putAway, takes }: Props) {
  const { tooltipOf } = useKeyNames();
  const { note_recording: live, note_recorded: result } = view;
  const text = notingText(view, putAway);
  if (text === null) return null;
  return (
    <section className={`recording-bar ${text.look}`} aria-label={text.label}>
      <output className="recording-said">
        <span className="recording-title">{text.title}</span>
        <span className="recording-notes">{text.detail}</span>
      </output>
      {live !== undefined && (
        <OpButton
          operation="record_stop"
          aria-label="ノートの録音を終える"
          title={tooltipOf("record_stop")}
          disabled={live.stopping}
          onClick={() => {
            takes.stop(live);
          }}
        >
          録音を終える
        </OpButton>
      )}
      {live === undefined && result !== undefined && (
        <OpButton
          operation="result_close"
          aria-label="ノートの録音の結果を片づける"
          title={tooltipOf("result_close")}
          onClick={() => {
            takes.putAway(result.take);
          }}
        >
          ×
        </OpButton>
      )}
    </section>
  );
}
