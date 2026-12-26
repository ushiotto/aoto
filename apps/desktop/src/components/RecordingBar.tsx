import type { TakeActions } from "../hooks/useTakes";
import type { MeterFeed } from "../hooks/useMeters";
import { lengthText, liveText, resultText } from "../logic/recordingText";
import { tooltipOf } from "../logic/keyHelp";
import type { Recording, TakeResult, View } from "../types";
import { LevelMeter } from "./LevelMeter";
import { OpButton } from "./OpButton";

interface Props {
  view: View;
  /** 片づけた結果 (テイクの名前)。 */
  putAway: string | null;
  takes: TakeActions;
  meters: MeterFeed;
}

/**
 * 録音の帯: 進んでいるあいだは、段階・届いている音の大きさ・書けた長さと、終えるボタン。終わったら、結果と、することを、片づけるまで出す。
 * 録音も結果も無ければ、何も出さない。
 */
export function RecordingBar({ view, putAway, takes, meters }: Props) {
  const { recording, take } = view;
  if (recording !== undefined) return <Live recording={recording} view={view} takes={takes} meters={meters} />;
  if (take === undefined || take.take === putAway) return null;
  return <Result result={take} takes={takes} />;
}

function Live({ recording, view, takes, meters }: Pick<Props, "view" | "takes" | "meters"> & { recording: Recording }) {
  const { title, detail, stoppable } = liveText(recording, view);
  return (
    <section className="recording-bar live" aria-label="録音">
      <output className="recording-title">{title}</output>
      <span className="recording-notes">{detail}</span>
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
    </section>
  );
}

function Result({ result, takes }: { result: TakeResult; takes: TakeActions }) {
  const { title, notes, troubled } = resultText(result);
  return (
    <section className={`recording-bar${troubled ? " troubled" : ""}`} aria-label="録音の結果">
      <output className="recording-title">{title}</output>
      <span className="recording-notes">{notes.join(" · ")}</span>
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
    </section>
  );
}
