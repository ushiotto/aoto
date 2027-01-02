// キーの無い操作のうち、音声ファイルを使うもの: サンプラーの音、オーディオクリップ、ファイルの取り込みと一覧。
import { pointer, request, screenOnly, TAB_THEN_ENTER } from "./keyPress";

/** サンプラーの欄にあるボタンへの行き方。 */
const IN_SAMPLER = `デバイスチェーンでサンプラーの「音を選ぶ…」を開き、${TAB_THEN_ENTER}`;

/** 音声ファイルから作った表の欄にあるボタンへの行き方。 */
const IN_TABLE = `デバイスチェーンでウェーブテーブルの表を own にして「表を選ぶ…」を開き、${TAB_THEN_ENTER}`;

/** 空のスロットの欄にあるボタンへの行き方。 */
const IN_SLOT = `オーディオトラックの空のスロットを {slot_select_left} {slot_select_right} {slot_select_up} {slot_select_down} で選び、下の欄で、${TAB_THEN_ENTER}`;
/** オーディオクリップの欄にあるボタンへの行き方。 */
const IN_CLIP = `オーディオクリップを選び、下の欄で、${TAB_THEN_ENTER}`;

export const SOUNDS = [
  pointer("sample_choose", "サンプラーの音を選ぶ", ["track_set_sample"], IN_SAMPLER),
  pointer("sample_clear", "サンプラーの音を外す", ["track_clear_sample"], IN_SAMPLER),
  pointer("table_choose", "ウェーブテーブルの表にする音声ファイルを選ぶ", ["track_set_table"], IN_TABLE),
  pointer("table_clear", "ウェーブテーブルの表にした音声ファイルを外す", ["track_clear_table"], IN_TABLE),
  pointer("clip_choose", "空のスロットに置く音声ファイルを選ぶ", ["clip_set_audio"], IN_SLOT),
  pointer("clip_loop", "オーディオクリップの音をくり返す・くり返さない", ["clip_set_loop_enabled"], IN_CLIP),
  pointer(
    "clip_shape",
    "オーディオクリップの区間・始まり・ループ・フェード・音量・高さを変える",
    ["clip_set_region", "clip_set_start", "clip_set_loop", "clip_set_sound"],
    "オーディオクリップを選び、下の欄のハンドルやつまみへ Tab で移り、{param_step_left} と {param_step_right} (細かくは {param_step_fine_left} と {param_step_fine_right})",
  ),
  request(
    "asset_import",
    "音声ファイル (WAV) を取り込む (空のスロットの欄では、そこに置く)",
    ["asset_import"],
    "aoto --live asset-import <PATH> [--track <TRACK> --scene <SCENE>]",
  ),
  request(
    "asset_locate",
    "見つからない音声ファイルを、同じ中身のファイルから戻す",
    ["asset_locate"],
    "aoto --live asset-locate <ASSET> <PATH>",
  ),
  request(
    "asset_swap",
    "音声ファイルを、別の中身のファイルに差し替える",
    ["asset_locate"],
    "aoto --live asset-locate --replace <ASSET> <PATH>",
  ),
  pointer(
    "asset_remove",
    "使われていない音声ファイルを、一覧から外す (ファイルは消えない)",
    ["asset_remove"],
    `音声ファイルの一覧を開き、${TAB_THEN_ENTER}`,
  ),
  request("asset_unused", "どこからも使われていない音声ファイルを調べる", ["asset_unused"], "aoto --live asset-unused"),
  request(
    "asset_purge",
    "使われていない音声ファイルを隔離する (30 日たったものは消える)",
    ["asset_purge"],
    "aoto --live asset-purge",
  ),
  request(
    "asset_restore",
    "隔離した音声ファイルを、もとの場所に戻す",
    ["asset_restore"],
    "aoto --live asset-restore [FOLDER]",
  ),
  request(
    "asset_collect",
    "写せなかった音声ファイルを、もとのフォルダから集める",
    ["asset_collect"],
    "aoto --live asset-collect <FOLDER>",
  ),
  screenOnly(
    "behind_close",
    "写せなかった音声ファイルの知らせを片づける",
    "読んだ知らせを画面から消すだけで、ファイルは変えない",
  ),
  request("asset_verify", "音声ファイルを、中身まで読んで確かめる", ["asset_verify"], "aoto --live asset-verify"),
  screenOnly(
    "assets_open",
    "プロジェクトの音声ファイルの一覧を出す",
    "一覧を出すだけで、何も送らない (CLI では show の assets と asset_files)",
  ),
  request(
    "sounds_open",
    "音を探す欄を開く・閉じる (Esc は、探す言葉を消してから閉じる)",
    ["sound_search"],
    "aoto --live sound-search [WORDS]",
  ),
  request(
    "sound_folder_add",
    "音を探すフォルダを足す (中身は読むだけ。調べるのは、別のボタン)",
    ["sound_folder_add"],
    "aoto --live sound-folder-add <FOLDER>",
  ),
  request(
    "sound_folder_remove",
    "音を探すフォルダから外す (中のファイルには触らない)",
    ["sound_folder_remove"],
    "aoto --live sound-folder-remove <FOLDER>",
  ),
  request("sound_scan", "音のフォルダを調べて、一覧を新しくする", ["sound_scan"], "aoto --live sound-scan"),
  request(
    "sound_filter",
    "見つけた音を、長さ・サンプリングレート・チャンネル数で絞る・絞るのをやめる",
    ["sound_search"],
    "aoto --live sound-search [WORDS] [--min-seconds <S>] [--max-seconds <S>] [--sample-rate <HZ>] [--channels <N>]",
  ),
  request("sound_retry", "音を、はじめから探し直す", ["sound_search"], "aoto --live sound-search [WORDS]"),
  screenOnly("table_open", "表にする音声ファイルを選ぶ欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
  screenOnly("sample_open", "サンプラーの音を選ぶ欄を開く・閉じる", "欄を開け閉めするだけで、中身は変えない"),
] as const;
