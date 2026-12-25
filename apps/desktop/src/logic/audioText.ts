// 音声の状態を、画面に出す言葉にする。React にも Tauri にも依存しない (依頼の組み立てと選択肢は src/logic/audio.ts)。
import type { AudioEventKind, AudioFailure, AudioStatus, AudioStream, AudioWarning, ChannelPair } from "../types";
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

/** 下の帯の小さな表示。動いていればレート、止まっていれば ✕。 */
export function indicatorText(status: AudioStatus | null): string {
  if (status === null) return "audio …";
  if (status.state === "running") return `audio ${(status.stream?.sample_rate ?? 0) / 1000}k`;
  return status.state === "failed" ? "audio ✕" : "audio —";
}

/** 音が出ない状態か (表示を目立たせる)。 */
export const isSilent = (status: AudioStatus | null): boolean => status !== null && status.state !== "running";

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
