import { useKeyNames } from "../hooks/useKeys";
import type { TakeActions } from "../hooks/useTakes";
import type { MeterFeed } from "../hooks/useMeters";
import { barText, lengthText, liveText } from "../logic/recordingText";
import type { Recording, TakeResult, View } from "../types";
import { LevelMeter } from "./LevelMeter";
import { OpButton } from "./OpButton";

export interface RecordingBarProps {
  view: View;
  /** 片づけた結果 (テイクの名前)。 */
  putAway: readonly string[];
  takes: TakeActions;
  meters: MeterFeed;
}

/**
 * 録音の帯: 進んでいるあいだは、段階・届いている音の大きさ・書けた長さと、終えるボタン。終わったら、結果と、することを、片づけるまで出す。
 * 録音も結果も無ければ、何も出さない。
 */
export function RecordingBar({ view, putAway, takes, meters }: RecordingBarProps) {
  const { recording, take } = view;
  const text = barText(view, putAway);
  if (text === null) return null;
  return (
    <section className={`recording-bar ${text.look}`} aria-label={text.label}>
      {/* 進みと結果は、同じ <output> に出す: 読み上げは、替わった文を 1 度だけ読む (数えている長さは、外に置く)。 */}
      <output className="recording-said">
        <span className="recording-title">{text.title}</span>
        <span className="recording-notes">{text.detail}</span>
      </output>
      {recording !== undefined && <Live recording={recording} view={view} takes={takes} meters={meters} />}
      {recording === undefined && take !== undefined && <Result result={take} takes={takes} />}
    </section>
  );
}

function Live({
  recording,
  view,
  takes,
  meters,
}: Pick<RecordingBarProps, "view" | "takes" | "meters"> & { recording: Recording }) {
  const { tooltipOf } = useKeyNames();
  const { stoppable } = liveText(recording, view);
  return (
    <>
      <LevelMeter label="録音の入力の大きさ" feed={meters} source="input" mono={recording.channels === 1} />
      <span className="recording-time" title="ディスクに書けたところまでの長さ">
        {lengthText(recording.frames, recording.sample_rate)}
      </span>
      <OpButton
        operation="record_stop"
        title={tooltipOf("record_stop")}
        disabled={!stoppable}
        onClick={() => {
          takes.stop(recording);
        }}
      >
        録音を終える
      </OpButton>
    </>
  );
}

function Result({ result, takes }: { result: TakeResult; takes: TakeActions }) {
  const { tooltipOf } = useKeyNames();
  return (
    <>
      <OpButton
        operation="takes_open"
        aria-label="録ったテイクの一覧"
        title={tooltipOf("takes_open")}
        onClick={() => {
          takes.show(true);
        }}
      >
        テイク…
      </OpButton>
      <OpButton
        operation="result_close"
        aria-label="録音の結果を片づける"
        title={tooltipOf("result_close")}
        onClick={() => {
          takes.putAway(result.take);
        }}
      >
        ×
      </OpButton>
    </>
  );
}
