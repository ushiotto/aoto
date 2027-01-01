// サンプラーの音と、ウェーブテーブルの表の、読み込みの状態を、画面に出す文と、できることにする。DOM に依存しない。
import type { Asset, AssetId, SampleForm, SampleState, SampleStatus, View } from "../types";
import { formatBytes } from "./bytes";
import { sampleIn, tableIn } from "./soundIndex";

/** 状態ごとに、利用者ができること。`choose` は別の音を選ぶ、`list` は足りないファイルの一覧を出す。 */
export type SampleRemedy = "locate" | "verify" | "choose" | "list";

export interface SampleNote {
  text: string;
  /** 鳴らないままで、放っておいても直らないか。 */
  stuck: boolean;
  remedies: readonly SampleRemedy[];
}

const wait = (text: string): SampleNote => ({ text, stuck: false, remedies: [] });
const stuck = (text: string, ...remedies: readonly SampleRemedy[]): SampleNote => ({ text, stuck: true, remedies });

/** 種類が増えると、ここで書くまで型が通らない。 */
const NOTES: Readonly<Record<SampleStatus, (state: SampleState) => SampleNote | null>> = {
  ready: ({ broken_samples: broken }) =>
    broken === 0 ? null : wait(`数でない値 (NaN・無限大) が ${broken} サンプルあり、0 にして鳴らしています`),
  loading: () => wait("読み込んでいます。終わるまで鳴りません"),
  waiting: () => wait("前の音が鳴り終わって、場所が空くのを待っています。空けば読み込みます"),
  streamed: ({ bytes }) =>
    wait(`上限に入らない長い音なので、鳴らしながら少しずつ読みます (まるごとなら ${formatBytes(bytes)})`),
  missing: () => stuck("ファイルが見つからないので、鳴りません。同じ中身のファイルを探してください", "locate", "list"),
  damaged: () =>
    stuck(
      "ファイルの中身が、取り込んだときと違うので、鳴りません。もとのファイルを探すか、直したあとで確かめ直してください",
      "locate",
      "verify",
    ),
  unreadable: () =>
    stuck("ファイルを読めないので、鳴りません。アクセス権などを直したあとで、確かめ直してください", "verify", "locate"),
  over_budget: ({ bytes, form }) =>
    stuck(
      form === "table"
        ? `使っている音と表の合計が上限を超えるので、鳴りません (この表は ${formatBytes(bytes)})。ほかの音か表を外すか、波形の少ない表を選んでください`
        : `使っている音の合計が上限を超えるので、鳴りません (この音は ${formatBytes(bytes)})。ほかのサンプラーやクリップの音を外すか、短い音を選んでください`,
      "choose",
    ),
  no_memory: ({ bytes, form }) =>
    stuck(
      `メモリが足りないので、鳴りません (この${form === "table" ? "表" : "音"}は ${formatBytes(bytes)})。空けたあとで、確かめ直してください`,
      "verify",
      "choose",
    ),
};

export const stateOf = (view: Pick<View, "samples">, asset: AssetId): SampleState | undefined =>
  sampleIn(view.samples, asset);

/** 音声ファイル `asset` を、`form` として鳴らす状態の説明。鳴らせて、言うことが無ければ null。 */
export function sampleNote(view: Pick<View, "samples">, asset: AssetId, form: SampleForm = "sound"): SampleNote | null {
  const state = form === "table" ? tableIn(view.samples, asset) : stateOf(view, asset);
  return state === undefined ? null : NOTES[state.state](state);
}

/** 絵を描く音。スロットの絵を、変わったときだけ描き直せるように、値だけで持つ。 */
export interface OutlineOf {
  asset: AssetId;
  /** 中身の指紋。 */
  sha256: string;
  /** 読み込みが済んでいるか。済むまで、アプリは絵を持っていない。 */
  ready: boolean;
}

export const outlineOf = (view: View, asset: Asset): OutlineOf => ({
  asset: asset.id,
  sha256: asset.source.content.sha256,
  ready: isDrawable(stateOf(view, asset.id)),
});

/** 絵があるか。少しずつ読む音も、確かめたときに作った絵がある。 */
const isDrawable = (state: SampleState | undefined): boolean => state?.state === "ready" || state?.state === "streamed";

/** 絵を描く表。 */
export const tableOutlineOf = (view: View, asset: Asset): OutlineOf => ({
  ...outlineOf(view, asset),
  ready: tableIn(view.samples, asset.id)?.state === "ready",
});
