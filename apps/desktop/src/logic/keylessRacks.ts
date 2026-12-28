// 操作の登録簿 (src/logic/keyless.ts) のうち、ラックの行。
import { pointer, screenOnly, TAB_THEN_ENTER } from "./keyPress";

export const RACKS = [
  pointer("rack_group", "エフェクトをラック (並列のチェーン) にする", ["rack_group"], TAB_THEN_ENTER),
  pointer("rack_ungroup", "ラックをほどく", ["rack_ungroup"], TAB_THEN_ENTER),
  pointer("rack_remove", "ラックを、中のデバイスごと消す", ["rack_remove"], TAB_THEN_ENTER),
  pointer("rack_chain_add", "ラックにチェーンを足す (ミュートして足す)", ["rack_chain_add"], TAB_THEN_ENTER),
  pointer("rack_chain_remove", "ラックのチェーンを消す", ["rack_chain_remove"], TAB_THEN_ENTER),
  pointer("rack_chain_rename", "ラックのチェーンの名前を変える", ["rack_chain_rename"], TAB_THEN_ENTER),
  pointer("rack_chain_mute", "ラックのチェーンをミュートする・戻す", ["rack_chain_set_mute"], TAB_THEN_ENTER),
  screenOnly("rack_chain_open", "ラックのチェーンを開く・たたむ", "見せるデバイスを選ぶだけで、中身は変えない"),
] as const;
