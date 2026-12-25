// 音声の設定 (出力デバイス・サンプルレート・バッファ) の、依頼の組み立てと表示。React にも Tauri にも依存しない。
// 何を選べるかは、アプリが返すデバイスの一覧 (`audio_devices`) で決まる。ここでは値を作らない。
import type {
  AudioChange,
  AudioDevice,
  AudioEventKind,
  AudioFailure,
  AudioReport,
  AudioSettings,
  AudioStatus,
  AudioWarning,
  Request,
} from "../types";
import { refusalText, type Outcome } from "./refusal";

/** 出力デバイスの一覧を読む。CLI の `aoto --live audio-devices`。 */
export const AUDIO_DEVICES: Request = { op: "audio_devices" };
/** 音声の状態を読む (デバイスは調べない)。CLI の `aoto --live audio-status`。 */
export const AUDIO_STATUS: Request = { op: "audio_status" };
/** 音声の流れを開き直す。CLI の `aoto --live audio-restart`。 */
export const AUDIO_RESTART: Request = { op: "audio_restart" };

/** 音声の設定を変える。CLI の `aoto --live audio-set --device … --sample-rate … --buffer …`。 */
export function audioSet(change: AudioChange): Request {
  return { op: "audio_set", ...change };
}

/** 画面が覚えている音声のこと: 状態と、最後に読んだデバイスの一覧。 */
export interface AudioSeen {
  status: AudioStatus | null;
  devices: readonly AudioDevice[];
  /** 採った一覧 (か、その失敗) の、読みの番号 ({@link Listing})。まだ 1 つも採っていなければ 0。 */
  listed: number;
  /** 最後に採った一覧の読みが失敗していたら、その理由。 */
  listError: string | null;
  /** 状態を 1 度も読めていないときの、読めなかった理由。 */
  statusError: string | null;
}

export const NO_AUDIO: AudioSeen = { status: null, devices: [], listed: 0, listError: null, statusError: null };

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
export type Listing = { ticket: number; devices: readonly AudioDevice[] } | { ticket: number; error: string };

/**
 * 一覧の読みの結果を採る。もっとあとに始めた読みの結果を、もう採っていれば、採らない: 答えは、頼んだ順に届くとは限らず、
 * 古い一覧が、設定する先 (既定のデバイス、選べるレート) を変えてはいけない。読めなかったときは、前の一覧を残して、理由を覚える。
 */
export function seeListing(seen: AudioSeen, listing: Listing): AudioSeen {
  if (listing.ticket <= seen.listed) return seen;
  return "error" in listing
    ? { ...seen, listed: listing.ticket, listError: listing.error }
    : { ...seen, listed: listing.ticket, listError: null, devices: listing.devices };
}

/** `ticket` 番めの読み (`audio_devices`) への答えを、その結果にする。一覧の付いていない答えは、読めなかったものとする。 */
export function listingOf(ticket: number, outcome: Outcome): Listing {
  if (!outcome.ok) return { ticket, error: refusalText(outcome.refusal) };
  const devices = outcome.view.audio?.devices;
  return devices === undefined ? { ticket, error: "the answer has no device list" } : { ticket, devices };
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

/** 設定の欄に出す、一覧を読めなかった理由。読めていれば null。 */
export const listErrorText = (seen: AudioSeen): string | null =>
  seen.listError === null ? null : `デバイスの一覧を読めません: ${seen.listError}`;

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

/** いまの設定を、選択肢の値にしたもの。 */
export function chosenValues(seen: AudioSeen): { device: string; rate: string; buffer: string } {
  const settings = seen.status?.settings;
  const rate = settings?.sample_rate ?? DEFAULT;
  const buffer = settings?.buffer ?? DEFAULT;
  return {
    device: chosenDeviceId(seen) ?? "",
    rate: rate === DEFAULT ? DEFAULT : String(rate.hz),
    buffer: buffer === DEFAULT ? DEFAULT : String(buffer.frames),
  };
}

/**
 * 設定の全体を、依頼 1 つぶんの変更にする (デバイス・レート・バッファを、いつも 3 つとも書く)。
 *
 * 行き先のデバイスが受け付けないレート・バッファは、同じ依頼の中で既定に戻す: 1 項目ずつ送ると、どの順でも断られる
 * 組み合わせがある (固定したデバイスが抜かれ、残ったデバイスが、選んであるレートを受け付けない)。
 * 行き先のデバイスが一覧に無ければ、何を受け付けるか分からないので、そのまま送る (アプリが、種類つきで断る)。
 */
function fitted(seen: AudioSeen, settings: AudioSettings): AudioChange {
  const { device, sample_rate: rate, buffer } = settings;
  const target = seen.devices.find((listed) => (device === DEFAULT ? listed.is_default : listed.id === device.id));
  if (target === undefined) return { device, sample_rate: rate, buffer };
  const range = target.buffer_frames;
  const rateFits = rate === DEFAULT || target.sample_rates.includes(rate.hz);
  const bufferFits = buffer === DEFAULT || (range !== null && buffer.frames >= range.min && buffer.frames <= range.max);
  return { device, sample_rate: rateFits ? rate : DEFAULT, buffer: bufferFits ? buffer : DEFAULT };
}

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

const FAILURES: Readonly<Record<AudioFailure, string>> = {
  device_lost: "デバイスが見つかりません",
  no_device: "出力デバイスがありません",
  unsupported: "デバイスがこの設定を受け付けません",
  open_failed: "デバイスを開けません",
  invalidated: "デバイスの設定が変わりました",
  permission_denied: "音声デバイスを使う許可がありません (システム設定のプライバシーで許可してください)",
  not_stopped: "前の音声の流れが、止まったと確かめられません",
};

const EVENTS: Readonly<Record<AudioEventKind, string>> = {
  started: "開きました",
  reconfigured: "設定を変えました",
  restarted: "開き直しました",
  device_lost: "デバイスがいなくなりました",
  default_changed: "既定の出力が替わりました",
  rate_changed: "デバイスのレートが外から変えられました",
  recovered: "立て直しました",
  setting_unavailable: "選んだレートかバッファを使えないので、デバイスの既定で開きました",
  open_failed: "開けませんでした",
  gave_up: "開き直すのをやめました (Restart で、もう 1 度試します)",
  reverted: "その設定ではデバイスが開かなかったので、設定は変えていません (前の設定で開き直しました)",
  permission_denied: "音声デバイスを使う許可がありません",
  preferences_reset: "設定ファイルを読めないので、既定の設定で始めました",
  preferences_not_saved: "設定ファイルに書けませんでした (設定は、アプリを終えるまで効きます)",
};

/** 下の帯の小さな表示。動いていればレート、止まっていれば ✕。 */
export function indicatorText(status: AudioStatus | null): string {
  if (status === null) return "audio …";
  if (status.state === "running") return `audio ${(status.stream?.sample_rate ?? 0) / 1000}k`;
  return status.state === "failed" ? "audio ✕" : "audio —";
}

/** 音が出ない状態か (表示を目立たせる)。 */
export const isSilent = (status: AudioStatus | null): boolean => status !== null && status.state !== "running";

/** 設定の欄に出す、いまの状態。`unread` は、状態をまだ読めていないときの、読めなかった理由 ({@link AudioSeen.statusError})。 */
export function stateText(status: AudioStatus | null, unread: string | null = null): string {
  if (status === null) return unread === null ? "読み込み中…" : `音声の状態を読めません: ${unread}`;
  if (status.state === "stopped") return "停止";
  if (status.state === "failed") {
    const retry = status.retry === null ? "" : ` · 開き直し ${status.retry.attempt}/${status.retry.attempts}`;
    return `失敗: ${FAILURES[status.reason]}${retry}`;
  }
  const { stream } = status;
  if (stream === null) return "動作中";
  const buffer = stream.buffer_frames === null ? "" : ` · ${stream.buffer_frames} フレーム`;
  return `動作中 · ${stream.name} · ${stream.sample_rate} Hz · ${stream.channels} ch${buffer}`;
}

/** 最後に起きたこと。まだ何も起きていなければ null。 */
export function lastEventText(status: AudioStatus | null): string | null {
  const last = status?.events.at(-1);
  return last === undefined ? null : EVENTS[last.kind];
}

const WARNINGS: Readonly<Record<AudioWarning, string>> = {
  preferences_reset: "設定ファイルを読めないので、既定の設定で始めました",
  preferences_not_saved: "設定ファイルに書けません (設定は、アプリを終えるまで効きます)",
};

/**
 * 設定ファイルについての注意。出来事 (最後に起きたこと 1 つ) と違って、あとから何が起きても消えない:
 * アプリが、設定ファイルに書けるまで出し続ける (`AudioStatus.warnings`)。
 */
export const warningTexts = (status: AudioStatus | null): readonly string[] =>
  (status?.warnings ?? []).map((warning) => WARNINGS[warning]);
