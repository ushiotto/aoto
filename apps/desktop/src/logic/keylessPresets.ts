// キーの無い操作のうち、利用者のライブラリ (プリセット) のもの (src/logic/keyless.ts の続き)。
import { request } from "./keyPress";

export const PRESETS = [
  request(
    "presets_open",
    "チェーンかデバイスかラックの、プリセットの一覧を読む (デバイスチェーンの欄)",
    ["preset_list"],
    "aoto --live preset-list",
  ),
  request(
    "preset_load",
    "プリセットを、チェーンかデバイスかラックに当てる・チェーンの末尾かラックのチェーンに足す (変わったら Undo 1 回で戻る。いまと同じ設定なら、段は増えない)",
    ["preset_load"],
    "aoto --live preset-load [--replaces <DEVICE> | --replaces-rack <RACK> | --chain <none | RACK.CHAIN>] <NAME> <TRACK>",
  ),
  request(
    "preset_save",
    "いまのチェーンかデバイスかラックを、プリセットとして保存する (同じ名前があれば、尋ねてから)",
    ["preset_save"],
    "aoto --live preset-save [--device <DEVICE> | --rack <RACK>] [--overwrite <SEEN>] <NAME> <TRACK>",
  ),
  request(
    "preset_rename",
    "プリセットの名前を変える",
    ["preset_rename"],
    "aoto --live preset-rename --seen <SEEN> <FROM> <TO>",
  ),
  request(
    "preset_delete",
    "プリセットを消す (尋ねてから)",
    ["preset_delete"],
    "aoto --live preset-delete --seen <SEEN> <NAME>",
  ),
  request("library_open", "ライブラリのフォルダを見せる", ["preset_list"], "aoto --live preset-list"),
  request("library_choose", "ライブラリのフォルダを選ぶ", ["library_set"], "aoto --live library-set <FOLDER>"),
  request("library_reset", "ライブラリのフォルダを、既定に戻す", ["library_set"], "aoto --live library-set"),
] as const;
