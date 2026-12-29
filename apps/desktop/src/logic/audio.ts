// 音声の設定 (出力デバイス・サンプルレート・バッファ・出力チャンネルの組) の、依頼の組み立てと表示。React にも Tauri にも依存しない。
// 何を選べるかは、アプリが返すデバイスの一覧 (`audio_devices`) で決まる。ここでは値を作らない。
import type {
  AudioChange,
  AudioDevice,
  AudioReport,
  AudioSettings,
  AudioStatus,
  ChannelPair,
  InputDevice,
} from "../types";
import type { OutsideRequest } from "./request";
import { refusalText, type SentOutcome } from "./refusal";

/** 出力デバイスの一覧を読む。CLI の `aoto --live audio-devices`。 */
export const AUDIO_DEVICES: OutsideRequest = { op: "audio_devices" };
/** 音声の状態を読む (デバイスは調べない)。CLI の `aoto --live audio-status`。 */
export const AUDIO_STATUS: OutsideRequest = { op: "audio_status" };
/** 音声の流れを開き直す。CLI の `aoto --live audio-restart`。 */
export const AUDIO_RESTART: OutsideRequest = { op: "audio_restart" };

/** 音声の設定を変える。CLI の `aoto --live audio-set --device … --sample-rate … --buffer … --channels …`。 */
export function audioSet(change: AudioChange): OutsideRequest {
  return { op: "audio_set", ...change };
}

/** 画面が覚えている音声のこと: 状態と、最後に読んだデバイスの一覧。 */
export interface AudioSeen {
  status: AudioStatus | null;
  devices: readonly AudioDevice[];
  /** 録音に使える入力デバイス。出力の一覧と、一緒に読む。 */
  inputs: readonly InputDevice[];
  /** 採った一覧 (か、その失敗) の、読みの番号 ({@link Listing})。まだ 1 つも採っていなければ 0。 */
  listed: number;
  /** 最後に採った一覧の読みが失敗していたら、その理由。 */
  listError: string | null;
  /** 状態を 1 度も読めていないときの、読めなかった理由。 */
  statusError: string | null;
}

export const NO_AUDIO: AudioSeen = {
  status: null,
  devices: [],
  inputs: [],
  listed: 0,
  listError: null,
  statusError: null,
};

/**
 * 届いた状態を採る。いま覚えているものより古ければ、採らない (番号 `serial` が大きいほうが新しい):
 * 依頼への答えと、アプリからの知らせは、起きた順に届くとは限らない。
 */
export function seeStatus(seen: AudioSeen, status: AudioStatus): AudioSeen {
  if (seen.status !== null && status.serial < seen.status.serial) return seen;
  return { ...seen, status, statusError: null };
}

/** 状態を読めなかった。まだ 1 度も読めていないときだけ、理由を覚える (知っている状態は、そのまま出す)。 */
export function seeStatusFailure(seen: AudioSeen, error: string): AudioSeen {
  return seen.status === null ? { ...seen, statusError: error } : seen;
}

/**
 * 依頼への答えに入っていた音声の報告から、状態を採る。一覧は、ここでは採らない: 一覧の新しさは、状態の番号では
 * 決まらない (デバイスが増えても減っても、状態の番号は進まないことがある)。読んだ順で決める ({@link seeListing})。
 */
export function seeReport(seen: AudioSeen, report: AudioReport | undefined): AudioSeen {
  return report === undefined ? seen : seeStatus(seen, report.status);
}

/**
 * 一覧の読み 1 回の結果。`ticket` は、画面が読みを始めるたびに 1 つ進める番号 (あとに始めた読みほど大きい)。
 */
export type Listing =
  | { ticket: number; devices: readonly AudioDevice[]; inputs: readonly InputDevice[] }
  | { ticket: number; error: string };

/**
 * 一覧の読みの結果を採る。もっとあとに始めた読みの結果を、もう採っていれば、採らない: 答えは、頼んだ順に届くとは限らず、
 * 古い一覧が、設定する先 (既定のデバイス、選べるレート) を変えてはいけない。読めなかったときは、前の一覧を残して、理由を覚える。
 */
export function seeListing(seen: AudioSeen, listing: Listing): AudioSeen {
  if (listing.ticket <= seen.listed) return seen;
  return "error" in listing
    ? { ...seen, listed: listing.ticket, listError: listing.error }
    : { ...seen, listed: listing.ticket, listError: null, devices: listing.devices, inputs: listing.inputs };
}

/** `ticket` 番めの読み (`audio_devices`) への答えを、その結果にする。一覧の付いていない答えは、読めなかったものとする。 */
export function listingOf(ticket: number, outcome: SentOutcome): Listing {
  if (!outcome.ok) return { ticket, error: refusalText(outcome.refusal) };
  const { devices, inputs = [] } = outcome.view.audio ?? {};
  return devices === undefined ? { ticket, error: "the answer has no device list" } : { ticket, devices, inputs };
}

/** 状態が運んでいる、いちばん新しい出来事の番号。出来事が無ければ 0。 */
export const lastEventSerial = (status: AudioStatus | null): number => status?.events.at(-1)?.serial ?? 0;

/**
 * 一覧を読み直すきっかけになる出来事の番号。`listedFor` (前に一覧を読んだときの、いちばん新しい出来事の番号) より
 * 新しい出来事を `status` が運んでいれば、その番号。なければ null (読み直さない)。
 *
 * 知らせは、出来事が無くても届く (間に合わなかった回数、開き直しの予定)。そのたびにデバイスを調べ直さない:
 * デバイスが増えた・減った・替わったことは、出来事として届く。
 */
export function newsSince(listedFor: number, status: AudioStatus | null): number | null {
  const latest = lastEventSerial(status);
  return latest > listedFor ? latest : null;
}

/** 「既定」を選ぶ値。デバイスの ID・レート・バッファの数とは重ならない。 */
export const DEFAULT = "default";

export interface Option {
  value: string;
  label: string;
}

/** システムの既定の出力についていく設定か。 */
export const followsDefault = (status: AudioStatus): boolean => status.settings.device === DEFAULT;

/** 設定が指しているデバイスの ID。既定についていくなら、いまの既定のデバイス。どれも無ければ null。 */
export function chosenDeviceId({ status, devices }: AudioSeen): string | null {
  if (status === null) return null;
  const { device } = status.settings;
  if (device !== DEFAULT) return device.id;
  return devices.find((listed) => listed.is_default)?.id ?? status.stream?.device ?? null;
}

/** 設定が指しているデバイス (一覧にあれば)。 */
export function chosenDevice(seen: AudioSeen): AudioDevice | undefined {
  const id = chosenDeviceId(seen);
  return seen.devices.find((listed) => listed.id === id);
}

/** デバイスの選択肢。選んであるデバイスが一覧にない (抜かれた) ときも、選択肢には残す。 */
export function deviceOptions(seen: AudioSeen): Option[] {
  const options = seen.devices.map((device) => ({
    value: device.id,
    label: device.is_default ? `${device.name} (既定)` : device.name,
  }));
  const id = chosenDeviceId(seen);
  return id === null || options.some((option) => option.value === id)
    ? options
    : [...options, { value: id, label: `${id} (見つかりません)` }];
}

/** 重なりを除いて、小さい順に並べる。 */
function numeric(values: readonly number[]): number[] {
  const unique = new Set(values);
  // oxlint-disable-next-line unicorn/no-array-sort -- 並べ替えるのは、ここで作った写し。toSorted は、tsconfig の lib (ES2022) にまだ無い
  return Array.from(unique).sort((a, b) => a - b);
}

/** サンプルレートの選択肢: 既定 (デバイスのいまのレート) と、デバイスが受け付けるレート。 */
export function rateOptions(seen: AudioSeen): Option[] {
  const device = chosenDevice(seen);
  const chosen = seen.status?.settings.sample_rate;
  const rates = numeric([
    ...(device?.sample_rates ?? []),
    ...(chosen === undefined || chosen === DEFAULT ? [] : [chosen.hz]),
  ]);
  return [
    { value: DEFAULT, label: device === undefined ? "既定" : `既定 (${device.sample_rate} Hz)` },
    ...rates.map((hz) => ({ value: String(hz), label: `${hz} Hz` })),
  ];
}

/** バッファの大きさの候補 (フレーム)。デバイスが受け付ける範囲に入るものだけを出す。 */
const BUFFER_SIZES = [32, 64, 128, 256, 512, 1024, 2048, 4096];

/** バッファの選択肢: 既定 (デバイスに任せる) と、デバイスが受け付ける範囲の大きさ。 */
export function bufferOptions(seen: AudioSeen): Option[] {
  const range = chosenDevice(seen)?.buffer_frames ?? null;
  const chosen = seen.status?.settings.buffer;
  const sizes = numeric([
    ...(range === null ? [] : BUFFER_SIZES.filter((frames) => frames >= range.min && frames <= range.max)),
    ...(chosen === undefined || chosen === DEFAULT ? [] : [chosen.frames]),
  ]);
  return [
    { value: DEFAULT, label: "既定" },
    ...sizes.map((frames) => ({ value: String(frames), label: `${frames} フレーム` })),
  ];
}

/** 最初の組。既定で、どのデバイスでも選べる (モノラルのデバイスには、左右の平均が出る)。 */
export const FIRST_PAIR: ChannelPair = "1/2";

/** デバイスにある出力チャンネルの組。最後に 1 つ余るチャンネルは、組にならない。モノラルのデバイスには、1 つもない。 */
export const pairsOf = (device: AudioDevice): ChannelPair[] =>
  Array.from(
    { length: Math.floor(device.channels / 2) },
    (_, index): ChannelPair => `${index * 2 + 1}/${index * 2 + 2}`,
  );

/** いま選べる組 (選んである組が、いまのデバイスに無ければ、それも残す)。 */
function choosablePairs(seen: AudioSeen): { pair: ChannelPair; there: boolean }[] {
  const device = chosenDevice(seen);
  const pairs = device === undefined ? [] : pairsOf(device);
  const chosen = seen.status?.settings.pair ?? FIRST_PAIR;
  const listed = pairs.map((pair) => ({ pair, there: true }));
  return pairs.includes(chosen) ? listed : [...listed, { pair: chosen, there: chosen === FIRST_PAIR }];
}

/** 出力チャンネルの組の選択肢: デバイスのチャンネル数から作る。 */
export const pairOptions = (seen: AudioSeen): Option[] =>
  choosablePairs(seen).map(({ pair, there }) => ({ value: pair, label: there ? pair : `${pair} (いまは無い)` }));

/** 組を選べない理由 (選ぶ欄を無効にして、横に出す)。選べるなら null。 */
export function pairLocked(seen: AudioSeen): string | null {
  const device = chosenDevice(seen);
  if (device === undefined) return "デバイスが一覧にない";
  if (device.channels === 1) return "1 ch なので左右の平均";
  return pairsOf(device).length > 1 ? null : `${device.channels} ch なので ${FIRST_PAIR} だけ`;
}

/** いまの設定を、選択肢の値にしたもの。 */
export function chosenValues(seen: AudioSeen): { device: string; rate: string; buffer: string; pair: string } {
  const settings = seen.status?.settings;
  const rate = settings?.sample_rate ?? DEFAULT;
  const buffer = settings?.buffer ?? DEFAULT;
  return {
    device: chosenDeviceId(seen) ?? "",
    rate: rate === DEFAULT ? DEFAULT : String(rate.hz),
    buffer: buffer === DEFAULT ? DEFAULT : String(buffer.frames),
    pair: settings?.pair ?? FIRST_PAIR,
  };
}

/**
 * 設定の全体を、依頼 1 つぶんの変更にする (デバイス・レート・バッファ・組を、いつも 4 つとも書く)。
 *
 * 行き先のデバイスが受け付けないレート・バッファ・組は、同じ依頼の中で既定に戻す: 1 項目ずつ送ると、どの順でも断られる
 * 組み合わせがある (固定したデバイスが抜かれ、残ったデバイスが、選んであるレートを受け付けない)。
 * 行き先のデバイスが一覧に無ければ、何を受け付けるか分からないので、そのまま送る (アプリが、種類つきで断る)。
 */
function fitted(seen: AudioSeen, settings: AudioSettings): AudioChange {
  const { device, sample_rate: rate, buffer, pair } = settings;
  const target = seen.devices.find((listed) => (device === DEFAULT ? listed.is_default : listed.id === device.id));
  if (target === undefined) return { device, sample_rate: rate, buffer, pair };
  const range = target.buffer_frames;
  const rateFits = rate === DEFAULT || target.sample_rates.includes(rate.hz);
  const bufferFits = buffer === DEFAULT || (range !== null && buffer.frames >= range.min && buffer.frames <= range.max);
  return {
    device,
    sample_rate: rateFits ? rate : DEFAULT,
    buffer: bufferFits ? buffer : DEFAULT,
    pair: pairsOf(target).includes(pair) ? pair : FIRST_PAIR,
  };
}

/** 画面で選んだこと 1 つ。送る直前に、そのときの設定から変更を作る。変えるものが無ければ null。 */
export type AudioChoice = (seen: AudioSeen) => AudioChange | null;

/** いまの設定の一部を替えた変更。まだ状態を読んでいなければ null (元にする設定が無い)。 */
function changed(seen: AudioSeen, change: Partial<AudioSettings>): AudioChange | null {
  return seen.status === null ? null : fitted(seen, { ...seen.status.settings, ...change });
}

/** デバイスを選んだ: そのデバイスに固定する。 */
export const deviceChange = (seen: AudioSeen, id: string): AudioChange | null => changed(seen, { device: { id } });

/**
 * 「既定についていく」を切り替えた。入れたら、既定についていく。切ったら、いま指しているデバイスに固定する
 * (指しているデバイスが無ければ、変えるものが無い: null)。
 */
export function followChange(seen: AudioSeen): AudioChange | null {
  if (seen.status === null) return null;
  if (!followsDefault(seen.status)) return changed(seen, { device: DEFAULT });
  const id = chosenDeviceId(seen);
  return id === null ? null : deviceChange(seen, id);
}

/** サンプルレートを選んだ。 */
export const rateChange = (seen: AudioSeen, value: string): AudioChange | null =>
  changed(seen, { sample_rate: value === DEFAULT ? DEFAULT : { hz: Number(value) } });

/** バッファの大きさを選んだ。 */
export const bufferChange = (seen: AudioSeen, value: string): AudioChange | null =>
  changed(seen, { buffer: value === DEFAULT ? DEFAULT : { frames: Number(value) } });

/** 出力チャンネルの組を選んだ。選択肢に無いもの (一覧が読み直された、など) なら null。 */
export function pairChange(seen: AudioSeen, value: string): AudioChange | null {
  const chosen = choosablePairs(seen).find(({ pair }) => pair === value);
  return chosen === undefined ? null : changed(seen, { pair: chosen.pair });
}

/** 音声について、画面に起きること: アプリからの知らせ、読んだ報告、読めなかった状態、一覧の読みの結果、欄の開け閉め。 */
export type AudioNotice =
  | { kind: "audio"; status: AudioStatus }
  | { kind: "heard"; report: AudioReport }
  | { kind: "unheard"; error: string }
  | { kind: "listed"; listing: Listing }
  | { kind: "preferences"; open: boolean };
