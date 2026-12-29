import type { ReactNode } from "react";
import type { BounceActions } from "../hooks/useBounce";
import { bounceLength, bounceUnready } from "../logic/bounceOrder";
import type { Track, View } from "../types";
import { BounceMore, BounceWhatFields } from "./BounceFields";
import { Dialog, type DialogChoice } from "./Dialog";

interface Props {
  view: View;
  track: Track;
  /** 開いている出力のレート。開いていなければ null。 */
  output: number | null;
  bounces: BounceActions;
  /** 進んでいる仕事の進み具合と、やめるボタン。 */
  progress: ReactNode;
}

const buttons = (why: string | null): readonly DialogChoice<"start" | "close">[] => [
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: false },
  { choice: "start", operation: "bounce_start", label: "バウンス", primary: true, unready: why },
];

/** トラックをバウンスするダイアログ: 何を、どれだけ、もとをどうするか。アプリが始めたら閉じる。進み具合は、下の帯に出る。 */
export function BounceDialog({ view, track, output, bounces, progress }: Props) {
  const { choices, choose, close, start, problem, job } = bounces;
  if (choices === null) return null;
  const why = bounceUnready(choices, track, job);
  const length = bounceLength(choices, track, view);
  return (
    <Dialog
      title={`${track.name} をバウンス`}
      buttons={buttons(why)}
      escape="close"
      onChoose={(choice) => {
        if (choice === "start") start(track, view);
        else close();
      }}
    >
      <p>デバイスを通した音を音声ファイルに書いて、新しいオーディオトラックにします。</p>
      <div className="export-fields">
        <BounceWhatFields view={view} track={track} choices={choices} choose={choose} />
        <BounceMore choices={choices} output={output} choose={choose} />
      </div>
      {length !== null && <p>書く長さ: {length}</p>}
      {why !== null && <p>{why}</p>}
      {problem !== null && (
        <p className="error" role="alert">
          {problem}
        </p>
      )}
      {progress}
    </Dialog>
  );
}
