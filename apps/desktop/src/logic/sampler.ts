// サンプラーが鳴らす音声ファイル: どれを選んでいるか、選ぶ・外す Command、一覧の探し方と書き方。DOM に依存しない。
import type { Asset, AssetId, AssetSource, Device, Pad, ParamId, Project, Track } from "../types";
import type { ScreenCommand } from "./action";
import type { KnobParam } from "./chain";
import type { HostId } from "./slots";

/** 音源のデバイス。サンプラーの設定も、ここに入っている (ほかの音源を選んでいても、残っている)。 */
export type Source = Extract<Device, { kind: "instrument" }>;

const isSourceDevice = (device: Device): device is Source => device.kind === "instrument";
const sourceIn = (track: Track | undefined): Source | undefined =>
  track?.devices.find((device): device is Source => isSourceDevice(device));

/** `device` がサンプラーとして鳴るなら、その設定。 */
export const samplerIn = (device: Device): Source | null =>
  isSourceDevice(device) && device.instrument === "sampler" ? device : null;

/** 音源がドラムのときの案内: パッドを作って直すのは、まだ CLI だけ。ほかの音源なら null。 */
export const drumsNote = (device: Device, pads: readonly Pad[] = []): string | null =>
  isSourceDevice(device) && device.instrument === "drums"
    ? `パッド ${pads.length} 枚 (足す・直すのは、いまは CLI の pad-add など)`
    : null;

export const assetOf = (project: Project, id: AssetId | null): Asset | null =>
  project.assets?.find((asset) => asset.id === id) ?? null;

/** トラック `id` の、サンプラーとして鳴る音源のデバイス。もう無い・ほかの音源・マスターなら null。 */
export function samplerOf(project: Project, id: HostId): Source | null {
  const source = sourceIn(project.tracks.find((track) => track.id === id));
  return source === undefined ? null : samplerIn(source);
}

/**
 * トラック `id` で鳴る音の名前: どのデバイスの、どの音声ファイルの、どの中身か。選んでいない・サンプラーではないなら null。
 * 中身が同じでも、別の音声ファイルなら別の音: 片方を外す・差し替える操作は、もう片方には効かない。
 */
export function soundOf(project: Project, id: HostId): string | null {
  const sampler = samplerOf(project, id);
  const asset = sampler && assetOf(project, sampler.sample);
  return sampler && asset && `${sampler.id} ${asset.id} ${asset.source.content.sha256}`;
}

/** 値が、選んでいる音の中の場所を指すパラメータ。音が替わると、同じ値でも別の場所になる。 */
const PLACES = ["smp_start", "smp_end", "smp_loop_start", "smp_loop_end", "smp_loop_fade_ms"] as const;
type Place = (typeof PLACES)[number];
export const isPlace = (param: KnobParam): param is Place => PLACES.some((place) => place === param);
/** どの音でも同じ意味の、デバイスのパラメータ。 */
export type FreeParam = Exclude<ParamId, Place>;

export const chooseSample = (track: Track, asset: Asset): ScreenCommand => ({
  type: "track_set_sample",
  track: { id: track.id },
  asset: { id: asset.id },
});

export const clearSample = (track: Track): ScreenCommand => ({ type: "track_clear_sample", track: { id: track.id } });

/** 比べるときの書き方: 全角と半角、大文字と小文字、濁点の書き方の違いを、なくす。 */
const plain = (text: string) => text.normalize("NFKC").toLowerCase();

/**
 * 名前に、`typed` の語 (空白で区切る) をすべて含むもの。新しく取り込んだものが先 (取り込んですぐ選べる)。
 */
export function searchAssets(assets: readonly Asset[], typed: string): Asset[] {
  const words = plain(typed)
    .split(/\s+/u)
    .filter((word) => word !== "");
  return assets.filter(({ source }) => words.every((word) => plain(source.name).includes(word))).toReversed();
}

/** 音の中の長さ (`250 ms`、`12.5 s`)。 */
export function secondsText(seconds: number): string {
  return seconds < 1 ? `${Math.round(seconds * 10_000) / 10} ms` : `${Math.round(seconds * 1000) / 1000} s`;
}

export const secondsOf = ({ frames, sample_rate: rate }: Pick<AssetSource, "frames" | "sample_rate">): number =>
  frames / rate;

/** 音声ファイルの長さと形式 (`1.5 s · 48 kHz · ステレオ`)。 */
export function formatText(source: AssetSource): string {
  const channels = source.channels === 1 ? "モノラル" : "ステレオ";
  return [secondsText(secondsOf(source)), `${source.sample_rate / 1000} kHz`, channels].join(" · ");
}
