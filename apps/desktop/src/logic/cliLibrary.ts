// 文書の外にあるもの (利用者のライブラリ、音のフォルダ、キーの割り当て) の依頼の、CLI の行。
import type { Request, SoundCursor, SoundQuery } from "../types";
import { liveLine, optionWords } from "./cliLine";
import { chainWords } from "./cliOrder";
import { argument } from "./cliWords";

/** 音の探し方のうち、書いたものだけ。`=` でつなぐのは、負の数をオプションと読ませないため。 */
const searchWords = (search: SoundQuery & { limit?: number; after?: SoundCursor }): string[] => {
  const words: Readonly<Record<string, string | number | undefined>> = {
    "min-seconds": search.min_seconds,
    "max-seconds": search.max_seconds,
    "sample-rate": search.sample_rate,
    channels: search.channels,
    limit: search.limit,
    after: search.after,
  };
  return Object.entries(words).flatMap(([name, value]) => (value === undefined ? [] : [`--${name}=${value}`]));
};

const takeWords = ({ take }: { take?: boolean }): string[] => (take === true ? ["--take"] : []);

export type LibraryRequest = Extract<
  Request,
  { op: `preset_${string}` | `sound_${string}` | `library_${string}` | "keys" | `keys_${string}` }
>;

export const isLibraryRequest = (request: Request): request is LibraryRequest =>
  /^((preset|sound|library)_|keys(_|$))/u.test(request.op);

export function libraryLine(request: LibraryRequest): string {
  switch (request.op) {
    case "preset_save":
      return liveLine("preset-save", [request.name, argument(request.track)], optionWords(request), [
        ...(request.device === undefined ? [] : ["--device", argument(request.device)]),
        ...(request.rack === undefined ? [] : ["--rack", argument(request.rack)]),
        ...(request.overwrite === undefined ? [] : ["--overwrite", request.overwrite]),
      ]);
    case "preset_list":
      return liveLine("preset-list", []);
    case "preset_load":
      return liveLine("preset-load", [request.name, argument(request.track)], optionWords(request), [
        ...(request.position === undefined ? [] : ["--position", String(request.position)]),
        ...(request.replaces === undefined ? [] : ["--replaces", argument(request.replaces)]),
        ...(request.replaces_rack === undefined ? [] : ["--replaces-rack", argument(request.replaces_rack)]),
        ...chainWords(request.chain),
      ]);
    case "preset_rename":
      return liveLine("preset-rename", [request.from, request.to], optionWords(request), ["--seen", request.seen]);
    case "preset_delete":
      return liveLine("preset-delete", [request.name], optionWords(request), ["--seen", request.seen]);
    case "library_set":
      return liveLine("library-set", request.folder === null ? [] : [request.folder], optionWords(request));
    case "keys":
      return liveLine("keys", []);
    case "keys_set":
      return request.keys.length === 0
        ? liveLine("keys-clear", [request.operation], optionWords(request))
        : liveLine("keys-set", [request.operation, ...request.keys], optionWords(request), takeWords(request));
    case "keys_reset":
      return liveLine(
        "keys-reset",
        request.operation === null ? [] : [request.operation],
        optionWords(request),
        takeWords(request),
      );
    case "sound_folders":
      return liveLine("sound-folders", []);
    case "sound_folder_add":
      return liveLine("sound-folder-add", [request.path], optionWords(request));
    case "sound_folder_remove":
      return liveLine("sound-folder-remove", [request.path], optionWords(request));
    case "sound_scan":
      return liveLine("sound-scan", [], optionWords(request));
    case "sound_search":
      return liveLine(
        "sound-search",
        request.words === undefined || request.words === "" ? [] : [request.words],
        [],
        searchWords(request),
      );
    case "sound_outline":
      return liveLine("sound-outline", [request.path], [], ["--seen", request.seen]);
    case "sound_tempo":
      return liveLine("sound-tempo", [request.path], [], ["--seen", request.seen]);
    case "sound_play":
      return liveLine(
        "sound-play",
        [request.path],
        [],
        [...(request.seen === undefined ? [] : ["--seen", request.seen]), ...(request.over ? ["--over"] : [])],
      );
    case "sound_stop":
      return liveLine("sound-stop", []);
    case "sound_play_set":
      return liveLine(
        "sound-play-set",
        [],
        [],
        [
          ...(request.level_db === undefined ? [] : [`--level=${request.level_db}`]),
          ...(request.on_choosing === undefined ? [] : [`--on-choosing=${request.on_choosing}`]),
          ...(request.follow_tempo === undefined ? [] : [`--follow-tempo=${request.follow_tempo}`]),
        ],
      );
    default:
      return request satisfies never;
  }
}
