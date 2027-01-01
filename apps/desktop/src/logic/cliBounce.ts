// 音をトラックにする依頼を、CLI の行にする: トラックやクリップの音から (`aoto --live bounce`、`aoto --live clip-slice`。切る前に一部を聞く
// `clip-hear` も)、音声ファイルから (`asset-import`、取り込みながら切り分ける `sound-slice`)。MIDI ファイルの
// `midi-read`・`midi-import`・`midi-export` も。
import type {
  BounceOrder,
  BounceWhat,
  ImportTarget,
  Request,
  SliceBy,
  SliceOrder,
  Spread,
  TableCutOrder,
  TableCycle,
  TableSource,
} from "../types";
import { liveLine, optionWords } from "./cliLine";
import { argument, quote } from "./cliWords";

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

export const cutWords = (by: SliceBy): string[] => {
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

const sourceWords = (source: TableSource): string[] =>
  source.type === "asset"
    ? ["--asset", argument(source.asset)]
    : ["--file", quote(source.path), ...(source.seen === undefined ? [] : ["--seen", quote(source.seen)])];

function cycleWords(cycle: TableCycle): string[] {
  switch (cycle.type) {
    case "pitch":
      return [];
    case "frames":
      return [`--cycle=${cycle.frames}`];
    case "note":
      return [`--note=${cycle.note}`];
    default:
      return cycle satisfies never;
  }
}

/** 音から表を切る行。 */
export function tableLine(request: Extract<Request, { order: TableCutOrder }>): string {
  const { source, track, start, end, cycle, waves, fade, dry_run, outline } = request.order;
  const words = [
    ...cycleWords(cycle),
    `--waves=${waves}`,
    ...(start === undefined ? [] : [`--start=${start}`]),
    ...(end === undefined ? [] : [`--end=${end}`]),
    `--fade=${fade}`,
    ...(dry_run === true ? ["--dry-run"] : []),
    ...(outline === true ? ["--outline"] : []),
  ];
  return liveLine("table-cut", [argument(track)], [...sourceWords(source), ...optionWords(request)], words);
}

/** クリップの音の一部を聞く行。 */
export function partLine(request: Extract<Request, { op: "clip_hear" }>): string {
  const { track, scene, start, end, over } = request;
  const words = [`--start=${start}`, `--end=${end}`, ...(over ? ["--over"] : [])];
  return liveLine("clip-hear", [argument(track), argument(scene)], optionWords(request), words);
}

/** 取り込んだ音の行き先の書き方。無ければ空。 */
function intoWords(into: Exclude<ImportTarget, { type: "sliced" }> | undefined): string[] {
  switch (into?.type) {
    case undefined:
      return [];
    case "slot":
      return ["--track", argument(into.track), "--scene", argument(into.scene)];
    case "sampler":
      return ["--sampler", argument(into.track)];
    case "table":
      return ["--table", argument(into.track)];
    case "new_audio_track":
      return ["--new-track", "--scene", argument(into.scene)];
    case "pad":
      return ["--drums", argument(into.track), "--pad", argument(into.pad)];
    case "new_pad":
      return ["--drums", argument(into.track), "--note", String(into.note)];
    default:
      return into satisfies never;
  }
}

/** 取り込む行。 */
export function importLine(request: Extract<Request, { op: "asset_import" }>): string {
  const { path, into, seen } = request;
  const options = [...(seen === undefined ? [] : ["--seen", quote(seen)]), ...optionWords(request)];
  return into?.type === "sliced"
    ? liveLine("sound-slice", [path, argument(into.scene)], options, cutWords(into.by))
    : liveLine("asset-import", [path], [...intoWords(into), ...options]);
}

const spreadWords = (spread: Spread) =>
  spread.type === "slots"
    ? ["--track", argument(spread.track), "--scene", argument(spread.scene)]
    : ["--drums", argument(spread.track), "--note", String(spread.note)];

/** まとめて取り込む行。 */
export function severalLine(request: Extract<Request, { op: "assets_import" }>): string {
  const { files, into } = request.order;
  return liveLine("assets-import", files, [...(into === undefined ? [] : spreadWords(into)), ...optionWords(request)]);
}

/** MIDI ファイルを読む・置く・書く行。 */
export function midiFileLine(request: Extract<Request, { op: `midi_${"read" | "import" | "export"}` }>): string {
  if (request.op === "midi_read") return liveLine("midi-read", [request.path]);
  if (request.op === "midi_export") {
    const { out, what } = request.order;
    return what.type === "song"
      ? liveLine("midi-export", [out], [], ["--song"])
      : liveLine("midi-export", [out, argument(what.track), argument(what.scene)]);
  }
  const { path, from, channel, track, scene, tempos_at: at } = request.order;
  const words = [
    `--from=${from}`,
    ...(channel === undefined ? [] : [`--channel=${channel}`]),
    ...(at === undefined ? [] : [`--tempos-at=${argument(at)}`]),
  ];
  return liveLine("midi-import", [path, argument(track), argument(scene)], optionWords(request), words);
}
