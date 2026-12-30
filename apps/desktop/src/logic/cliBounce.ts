// トラックやクリップの音から、新しいトラックを作る依頼を、CLI の行にする (`aoto --live bounce`、`aoto --live clip-slice`)。切る前に一部を聞く `clip-hear` も。
import type { BounceOrder, BounceWhat, Request, SliceBy, SliceOrder } from "../types";
import { liveLine, optionWords } from "./cliLine";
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

const cutWords = (by: SliceBy): string[] => {
  switch (by.type) {
    case "hits":
      return [];
    case "grid":
      return [`--grid=${by.beats}`];
    case "at":
      return by.frames.map((frame) => `--at=${frame}`);
    default:
      return by satisfies never;
  }
};

/** クリップを切る行。 */
export function sliceLine(request: Extract<Request, { order: SliceOrder }>): string {
  const { track, scene, by, dry_run } = request.order;
  const words = [...cutWords(by), ...(dry_run === true ? ["--dry-run"] : [])];
  return liveLine("clip-slice", [argument(track), argument(scene)], optionWords(request), words);
}

/** クリップの音の一部を聞く行。 */
export function partLine(request: Extract<Request, { op: "clip_hear" }>): string {
  const { track, scene, start, end, over } = request;
  const words = [`--start=${start}`, `--end=${end}`, ...(over ? ["--over"] : [])];
  return liveLine("clip-hear", [argument(track), argument(scene)], optionWords(request), words);
}
