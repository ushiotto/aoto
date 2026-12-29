// トラックのバウンスを、CLI の行にする (`aoto --live bounce`)。
import type { BounceOrder, BounceWhat } from "../types";
import { argument } from "./cliWords";

/** 何を鳴らすかの、番号で書くところ。 */
export const bouncePlaces = ({ track, what }: BounceOrder): string[] => [
  argument(track),
  ...(what.type === "clip" ? [argument(what.scene)] : []),
];

const turnWords = (what: BounceWhat): string[] =>
  what.type === "song" ? ["--song"] : [`--turns=${what.turns}`, ...(what.settled ? ["--settled"] : [])];

export const bounceWords = (order: BounceOrder): string[] => [
  ...turnWords(order.what),
  ...(order.replace ? ["--replace"] : []),
  ...(order.sample_rate === undefined ? [] : [`--sample-rate=${order.sample_rate}`]),
];
