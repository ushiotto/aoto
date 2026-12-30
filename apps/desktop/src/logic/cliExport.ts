// 音の書き出しを、CLI の行にする (`aoto --live render`)。
import type { ExportOrder, ExportTail, ExportWhat } from "../types";
import { argument } from "./cliWords";

/** 何を、どれだけ鳴らすか。 */
function whatWords(what: ExportWhat): string[] {
  switch (what.type) {
    case "playing":
      return [`--bars=${what.bars}`];
    case "launched":
      return [
        `--bars=${what.bars}`,
        ...(what.scene === undefined ? [] : ["--scene", argument(what.scene)]),
        ...(what.clips ?? []).flatMap((clip) => ["--clip", argument(clip.track), argument(clip.scene)]),
      ];
    case "song":
      return [
        "--song",
        ...(what.from === undefined ? [] : [`--from=${argument(what.from)}`]),
        ...(what.to === undefined ? [] : [`--to=${argument(what.to)}`]),
      ];
    default:
      return what satisfies never;
  }
}

/** 終わりのあとに足すもの。 */
function tailWords(tail: ExportTail): string[] {
  switch (tail.type) {
    case "seconds":
      return tail.seconds === 0 ? [] : [`--tail=${tail.seconds}`];
    case "silent":
      return ["--tail=silent", `--tail-limit=${tail.limit}`];
    default:
      return tail satisfies never;
  }
}

/** 書き出す先のほかの、注文の書き方。 */
export const exportWords = (order: ExportOrder): string[] => [
  ...whatWords(order.what),
  ...(order.tail === undefined ? [] : tailWords(order.tail)),
  ...(order.seed === undefined ? [] : [`--seed=${order.seed}`]),
  ...(order.click ? ["--click"] : []),
  `--sample-rate=${order.sample_rate}`,
  `--format=${order.format}`,
  ...(order.stems === true ? ["--stems"] : []),
  ...(order.normalize === undefined ? [] : [`--normalize=${order.normalize}`]),
  ...(order.lufs === undefined ? [] : [`--lufs=${order.lufs}`]),
  ...(order.true_peak === undefined ? [] : [`--true-peak=${order.true_peak}`]),
  ...(order.dither === true ? ["--dither"] : []),
];
