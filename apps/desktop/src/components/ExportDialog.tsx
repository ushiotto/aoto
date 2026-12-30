import type { ReactNode } from "react";
import type { ExportActions } from "../hooks/useExport";
import { fileName } from "../logic/cli";
import { rateOf, sceneIn, unready } from "../logic/exportOrder";
import { chosenSlot, type Chosen } from "../logic/slots";
import type { Job, View } from "../types";
import { Dialog, type DialogChoice } from "./Dialog";
import { ExportShape, ExportStems, ExportTailFields } from "./ExportFields";
import { ExportLevel } from "./ExportLevel";
import { ExportWhatFields } from "./ExportWhat";

interface Props {
  view: View;
  /** 選んであるスロット。そのシーンを、はじめの案にする。 */
  selected: Chosen | null;
  /** 開いている出力のレート。開いていなければ null。 */
  output: number | null;
  exports: ExportActions;
  /** 音ではなく、ノートを書き出すところ。 */
  notes: ReactNode;
  /** 進んでいる書き出し。無ければ null。 */
  running: Job | null;
  /** その進み具合と、やめるボタン。 */
  progress: ReactNode;
}

const buttons = (out: string | null, why: string | null): readonly DialogChoice<"start" | "place" | "close">[] => [
  ...(out === null
    ? []
    : [
        {
          choice: "place",
          operation: "export_place",
          label: "保存先を選び直す…",
          primary: false,
          apart: true,
        } as const,
      ]),
  { choice: "close", operation: "cancel", label: "閉じる (Esc)", primary: false },
  {
    choice: "start",
    operation: "export_start",
    label: out === null ? "書き出す…" : "書き出す",
    primary: true,
    unready: why,
  },
];

/** 音を書き出すダイアログ: 何を、どこまで、どの形で。「書き出す」で保存先を尋ね、アプリが始めたら閉じる。 */
export function ExportDialog({ view, selected, output, exports, notes, running, progress }: Props) {
  const { choices, choose, out, problem } = exports;
  const scene = sceneIn(choices, chosenSlot(selected)?.scene ?? null, view);
  const rate = rateOf(choices, output);
  const why = unready(choices, view, running);
  return (
    <Dialog
      title="音を書き出す"
      buttons={buttons(out, why)}
      escape="close"
      onChoose={(choice) => {
        if (choice === "start") exports.start(view, { scene, rate });
        else if (choice === "place") exports.place(view);
        else exports.show(false);
      }}
    >
      <div className="export-fields">
        <ExportWhatFields view={view} choices={choices} scene={scene} choose={choose} />
        <ExportTailFields view={view} choices={choices} choose={choose} />
        <ExportShape choices={choices} rate={rate} choose={choose} />
        <ExportLevel view={view} choices={choices} choose={choose} />
        <ExportStems choices={choices} choose={choose} />
        {notes}
      </div>
      {out !== null && (
        <p className="fit" title={out}>
          保存先: {fileName(out)}
        </p>
      )}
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
