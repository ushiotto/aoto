// 音声の状態を、画面に出す言葉にする。React にも Tauri にも依存しない (依頼の組み立てと選択肢は src/logic/audio.ts)。
import type {
  AudioEventKind,
  AudioFailure,
  AudioStatus,
  AudioStream,
  AudioWarning,
  ChannelPair,
  LongDrive,
  LongTrouble,
  SampleStatus,
} from "../types";
import { FIRST_PAIR, type AudioSeen } from "./audio";

/** 設定の欄に出す、一覧を読めなかった理由。読めていれば null。 */
export const listErrorText = (seen: AudioSeen): string | null =>
  seen.listError === null ? null : `デバイスの一覧を読めません: ${seen.listError}`;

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
  channels_changed: "デバイスのチャンネル数が外から変えられました",
  recovered: "立て直しました",
  setting_unavailable: "選んだレート・バッファ・出力チャンネルのどれかを使えないので、デバイスの既定で開きました",
  open_failed: "開けませんでした",
  gave_up: "開き直すのをやめました (Restart で、もう 1 度試します)",
  reverted: "その設定ではデバイスが開かなかったので、設定は変えていません (前の設定で開き直しました)",
  permission_denied: "音声デバイスを使う許可がありません",
  preferences_reset: "設定ファイルを読めないので、既定の設定で始めました",
  preferences_not_saved: "設定ファイルに書けませんでした (設定は、アプリを終えるまで効きます)",
};

/** 下の帯の小さな表示。動いていればレート (長い音を読めなければ ! つき)、止まっていれば ✕。 */
export function indicatorText(status: AudioStatus | null): string {
  if (status === null) return "audio …";
  if (status.state === "running") {
    return `audio ${(status.stream?.sample_rate ?? 0) / 1000}k${cannotRead(status) ? " !" : ""}`;
  }
  return status.state === "failed" ? "audio ✕" : "audio —";
}

/** 音が出ない状態か (表示を目立たせる)。 */
export const isSilent = (status: AudioStatus | null): boolean => status !== null && status.state !== "running";

/** 鳴らしながら読む長い音を、いま読めないか。前に間に合わなかっただけなら、当てはまらない。 */
const cannotRead = ({ long_sounds: long }: AudioStatus): boolean =>
  long.drive !== "answers" || long.troubles.some(({ unread }) => unread !== null);

/** 下の帯の表示を、目立たせるか。 */
export const needsNotice = (status: AudioStatus | null): boolean =>
  isSilent(status) || (status !== null && cannotRead(status));

/** 音が出ているチャンネル。選んである組と違えば、選んである組も。 */
function outputText({ pair }: AudioStream, chosen: ChannelPair): string {
  const actual = pair === null ? "左右の平均" : `出力 ${pair}`;
  return (pair ?? FIRST_PAIR) === chosen ? actual : `${actual} (選択は ${chosen})`;
}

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
  return `動作中 · ${stream.name} · ${stream.sample_rate} Hz · ${stream.channels} ch · ${outputText(stream, status.settings.pair)}${buffer}`;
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

const DRIVES: Readonly<Record<LongDrive, string | null>> = {
  answers: null,
  not_answering:
    "音声ファイルのあるドライブが答えないので、長い音の続きは鳴りません。答えるか、別のところに保存し直せば、また鳴ります",
  gave_up:
    "答えないドライブが多いので、長い音を読むのをやめています。どれかが答えるのを待つか、アプリを起動し直してください",
};

const UNREAD: Partial<Readonly<Record<SampleStatus, string>>> = {
  missing: "ファイルが見つかりません",
  damaged: "ファイルの中身が、取り込んだときと違います",
  no_memory: "メモリが足りません",
};

/** 長い音 1 つの、鳴らなかったところ。 */
function troubleText({ name, late_ms: late, unread }: LongTrouble): string {
  const silent = `${name}: 読むのが間に合わず、合わせて ${late} ms 鳴りませんでした`;
  if (unread === null) return silent;
  return `${name}: ${UNREAD[unread] ?? "ファイルを読めません"}。続きは鳴りません`;
}

/** 長い音の知らせを、何行まで出すか。 */
const MOST_LONG = 3;

/** 鳴らしながら少しずつ読む長い音の、うまくいっていないこと。1 つが 1 行で、多ければ、残りは数だけ。なければ空。 */
export function longSoundTexts(status: AudioStatus | null): readonly string[] {
  if (status === null) return [];
  const { drive, troubles } = status.long_sounds;
  const told = DRIVES[drive];
  const all = [...(told === null ? [] : [told]), ...troubles.map((trouble) => troubleText(trouble))];
  const rest = all.length - MOST_LONG;
  return rest > 0 ? [...all.slice(0, MOST_LONG), `ほか ${rest} 件`] : all;
}
