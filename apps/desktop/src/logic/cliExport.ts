// 音の書き出しを、CLI の行にする (`aoto --live render`)。
import type { ExportOrder, ExportWhat } from "../types";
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
      return ["--song", `--tail=${what.tail}`];
    default:
      return what satisfies never;
  }
}

/** 書き出す先のほかの、注文の書き方。 */
export const exportWords = (order: ExportOrder): string[] => [
  ...whatWords(order.what),
  ...(order.seed === undefined ? [] : [`--seed=${order.seed}`]),
  ...(order.click ? ["--click"] : []),
  `--sample-rate=${order.sample_rate}`,
  `--format=${order.format}`,
];
