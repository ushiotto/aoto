// サンプラーとオーディオクリップの欄と、音声ファイルの一覧を撮る状態。台本は visual/scripts/dialogs.ts (読み込みの状態は、アプリの答えで決まる)。
import { PAD_SHOTS } from "./padShots";
import type { Shot } from "./shots";
import { SLICE_SHOTS } from "./sliceShots";
import { TIDY_SHOTS } from "./tidyShots";

export const SAMPLER_SHOTS: Shot[] = [
  ...PAD_SHOTS,
  ...SLICE_SHOTS,
  ...TIDY_SHOTS,
  {
    name: "sampler",
    shows: "サンプラーの音: 波形の上に、鳴らす区間・ループ・クロスフェードのハンドルがある",
    script: "demo",
    dialogs: { script: "sampler", presses: ["Break のデバイスチェーン", "Break 1 Source"], shows: null },
    seen: { ".chain .wave-plot": 1, ".chain .wave-handle": 5 },
  },
  {
    name: "sampler-choose",
    shows: "音を選ぶ欄: プロジェクトの音声ファイルの一覧と検索、取り込みと、外す",
    script: "demo",
    dialogs: { script: "sampler", presses: ["Break のデバイスチェーン", "Break 1 Source", "音を選ぶ…"], shows: null },
    seen: { ".sample-search": 1, "[data-operation=asset_import]": 1 },
  },
  {
    name: "sampler-missing",
    shows: "音のファイルが見つからない。欄に理由とできることが、下の帯にしるしが出る。区間は動かせる",
    script: "demo",
    dialogs: { script: "sampler_missing", presses: ["Break のデバイスチェーン", "Break 1 Source"], shows: null },
  },
  {
    name: "clip-sound",
    shows: "オーディオクリップ: スロットに鳴らす区間の波形、下の欄に区間・始まり・ループ・フェードのハンドルとつまみ",
    script: "demo",
    dialogs: { script: "clips", presses: [], slot: { right: 6, down: 0 }, shows: null },
    seen: { ".wave-plot": 1, ".clip-sound .dial": 6 },
  },
  {
    name: "clip-warp",
    shows:
      "ワープを入れたオーディオクリップ: 区間の小節の数ともとのテンポ、波形の上のマーカーの帯と拍の線。2 つめのマーカーを選んである",
    script: "demo",
    dialogs: { script: "clips_warped", presses: [], slot: { right: 6, down: 0 }, shows: null },
    marker: 2,
    seen: { ".wave-plot": 1, ".clip-sound .dial": 6, ".marker-strip": 1, ".warp-bar :is(button, input)": 11 },
  },
  {
    name: "clip-warp-drag",
    shows:
      "ワープのマーカーを動かしているところ。帯の下の端に打音の頭の印。離すまでは画面だけで、拍の線とフェードも途中の姿",
    script: "demo",
    dialogs: { script: "clips_warped", presses: [], slot: { right: 6, down: 0 }, shows: null },
    marker: 2,
    drags: 90,
    seen: { ".marker-strip.dragging": 1, ".warp-bar :is(button, input)": 11 },
  },
  {
    name: "clip-warp-dense",
    shows: "打音が多すぎる音: 印は頭から 4,096 個だけで、付けなかった数を、波形の下で言う",
    script: "demo",
    dialogs: { script: "clips_dense", presses: [], slot: { right: 6, down: 0 }, shows: null },
    seen: { ".marker-strip": 1, ".wave-plot": 1 },
  },
  {
    name: "clip-wave-near",
    shows:
      "波形を 4 倍に拡大したところ: どこを見ているかと戻り方、見えていないハンドルとマーカーの数。マーカーの帯と拍の線も同じ範囲",
    script: "demo",
    dialogs: {
      script: "clips_near",
      presses: ["波形を拡大", "波形を拡大"],
      slot: { right: 6, down: 0 },
      shows: null,
    },
    marker: 2,
    seen: { ".marker-strip": 1, ".wave-beyond": 2, ".wave-sight": 1 },
  },
  {
    name: "clip-wave-samples",
    shows: "打音の多い音を 1,024 倍に拡大したところ: サンプルを結ぶ線で描き、全体では付けられなかった打音の印が付く",
    script: "demo",
    dialogs: {
      script: "clips_dense",
      presses: Array.from({ length: 10 }, () => "波形を拡大"),
      slot: { right: 6, down: 0 },
      shows: null,
    },
    seen: { ".marker-strip": 1, ".wave-beyond": 2, ".wave-sight": 1 },
  },
  {
    name: "clip-warp-blocked",
    shows:
      "差し替えた音のレートが低く、まんなかの区間のもとのテンポが範囲の外: どの区間か・何ができるかを、波形の下で言う",
    script: "demo",
    dialogs: { script: "clips_blocked", presses: [], slot: { right: 6, down: 0 }, shows: null },
    marker: 4,
    seen: { ".marker-strip": 1, ".wave-note": 2, ".warp-bar :is(button, input)": 11 },
  },
  {
    name: "clip-missing",
    shows: "オーディオクリップのファイルが見つからない。理由とできることが出て、区間は動かせる",
    script: "demo",
    dialogs: { script: "clips_missing", presses: [], slot: { right: 6, down: 0 }, shows: null },
    seen: { ".wave-plot": 1, ".clip-sound .dial": 6 },
  },
  {
    name: "clip-empty",
    shows: "オーディオトラックの空のスロット: 置く音声ファイルを選ぶか、取り込む",
    script: "demo",
    dialogs: { script: "clips", presses: [], slot: { right: 6, down: 5 }, shows: null },
    seen: { ".sample-search": 1, "[data-operation=asset_import]": 1 },
  },
  {
    name: "assets-missing",
    shows: "音声ファイルの一覧: 見つからないものが先頭。探す・差し替える・中身を確かめる",
    script: "demo",
    dialogs: { script: "sampler_missing", presses: ["使えない音声ファイル 1 件"], shows: "音声ファイル" },
  },
];
