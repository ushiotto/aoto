// 仕事の名前。進み具合と、断りの文が使う。
import type { JobKind } from "../types";

export const JOB_NAMES: Readonly<Record<JobKind, string>> = {
  import: "音声ファイルの取り込み",
  locate: "音声ファイルの差し替え",
  collect: "音声ファイルの収集",
  verify: "音声ファイルの確認",
  unused: "使われていない音声ファイルの確認",
  purge: "使われていない音声ファイルの隔離",
  restore: "隔離した音声ファイルの復元",
  save: "音声ファイルごとの保存",
  recover: "作業の取り戻し",
  take: "録音したテイクの取り込み",
  takes: "録音したテイクの一覧",
  library: "ライブラリの読み書き",
  preset: "プリセットの読み込み",
  sounds: "音の索引の読み込み",
  scan: "音のフォルダの確認",
  outline: "音の波形の読み込み",
  tempo: "音のテンポの推定",
  export: "音の書き出し",
  bounce: "トラックのバウンス",
  table_cut: "音から切る表の作成",
  table_ask: "音の切るところの確認",
  midi: "MIDI ファイルの読み書き",
};
