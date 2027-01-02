// 操作の登録簿 (src/logic/keyless.ts) のうち、ラックの行。
import { pointer, screenOnly, TAB_THEN_ENTER } from "./keyPress";

export const RACKS = [
  pointer("rack_group", "エフェクトをラック (並列のチェーン) にする", ["rack_group"], TAB_THEN_ENTER),
  pointer("rack_ungroup", "ラックをほどく", ["rack_ungroup"], TAB_THEN_ENTER),
  pointer(
    "rack_move",
    "ラックを、中のデバイスごと並べ替える (つまみをドラッグ)",
    ["rack_move"],
    "ラックの見出しへ Tab で移り、{device_shift_up} / {device_shift_down}",
  ),
  pointer("rack_bypass", "ラックをまるごとバイパスする・戻す", ["rack_set_bypass"], TAB_THEN_ENTER),
  pointer("rack_remove", "ラックを、中のデバイスごと消す", ["rack_remove"], TAB_THEN_ENTER),
  pointer("rack_chain_add", "ラックにチェーンを足す (ミュートして足す)", ["rack_chain_add"], TAB_THEN_ENTER),
  pointer(
    "rack_chain_duplicate",
    "ラックのチェーンを、すぐ下に複製する (ミュートして足す)",
    ["rack_chain_duplicate"],
    TAB_THEN_ENTER,
  ),
  pointer("rack_chain_remove", "ラックのチェーンを消す", ["rack_chain_remove"], TAB_THEN_ENTER),
  pointer("rack_chain_rename", "ラックのチェーンの名前を変える", ["rack_chain_rename"], TAB_THEN_ENTER),
  pointer("rack_chain_mute", "ラックのチェーンをミュートする・戻す", ["rack_chain_set_mute"], TAB_THEN_ENTER),
  screenOnly("rack_chain_open", "ラックのチェーンを開く・たたむ", "見せるデバイスを選ぶだけで、中身は変えない"),
  pointer("macro_add", "ラックにマクロを足す", ["macro_add"], TAB_THEN_ENTER),
  pointer("macro_remove", "マクロを消す", ["macro_remove"], TAB_THEN_ENTER),
  pointer("macro_rename", "マクロの名前を変える", ["macro_rename"], TAB_THEN_ENTER),
  pointer(
    "macro_map",
    "マクロの先を、つまみを押して選ぶ",
    ["macro_map"],
    "マクロの設定の「＋ 先を選ぶ」の一覧へ Tab で移り、矢印で選ぶ",
  ),
  pointer("macro_range", "マクロの先の範囲を変える", ["macro_map"], "範囲の欄へ Tab で移り、書いて Enter"),
  screenOnly(
    "macro_map_end",
    "マクロの先を、つまみで選ぶのを終える",
    "選んでいるあいだだけの操作で、曲は何も変わらない",
  ),
  pointer("macro_unmap", "マクロの先を外す", ["macro_unmap"], TAB_THEN_ENTER),
  screenOnly("macro_open", "マクロの設定を開く・たたむ", "見せるものを選ぶだけで、中身は変えない"),
] as const;
