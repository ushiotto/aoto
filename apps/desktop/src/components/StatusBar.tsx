import { assetMark } from "../logic/assets";
import type { AudioSeen } from "../logic/audio";
import { indicatorText, isSilent, stateText } from "../logic/audioText";
import { tooltipOf } from "../logic/keyHelp";
import { currentNotice } from "../logic/protection";
import { recoveryMark } from "../logic/recoveryDialog";
import { statusLine, statusText, type SessionState } from "../logic/session";
import type { JobId } from "../types";
import { JobProgress } from "./JobProgress";
import { OpButton } from "./OpButton";

interface Props {
  /** 最後の操作と、いまの表示 (保存していない編集が書き留められているかを、ここから読む)。 */
  status: Pick<SessionState, "last" | "waiting" | "view" | "told" | "job" | "checked">;
  /** 音声の状態 (まだ読めていなければ、読めなかった理由)。 */
  audio: Pick<AudioSeen, "status" | "statusError">;
  /** 音声の設定の欄を開いているか。 */
  preferences: boolean;
  showPreferences: (open: boolean) => void;
  showShortcuts: (open: boolean) => void;
  /** 前の起動が残した、保存していない作業の一覧を出す。 */
  showRecovery: () => void;
  /** 音声ファイルの一覧を出す。 */
  showAssets: (open: boolean) => void;
  /** 進んでいる仕事をやめる。 */
  cancelJob: (job: JobId) => void;
}

/**
 * 下の帯: 最後の操作 (答えを待っているあいだは、その依頼) と同じ意味の CLI コマンドと、その結果。
 * 仕事 (音声ファイルの取り込みなど) が進んでいるあいだは、進み具合と、やめるボタンも出す。
 * 右の端は、使えない音声ファイルのしるし (あるときだけ。押すと、一覧が出る)、前の起動が残した作業のしるし (あるときだけ。押すと、一覧が出る)、ショートカットの一覧を開くボタンと、音声の状態 (押すと、設定の欄が開く)。
 */
export function StatusBar({
  status,
  audio,
  preferences,
  showPreferences,
  showShortcuts,
  showRecovery,
  showAssets,
  cancelJob,
}: Props) {
  const line = statusLine(status);
  const result = statusText(status);
  // 保存していない編集が書き留められていないあいだは、そのことを出し続ける (書き留められていれば、何も出さない)。
  const unprotected = currentNotice(status);
  const broken = assetMark(status.view, status.checked);
  const leftover = recoveryMark(status.view);
  return (
    <footer className="status">
      <span className="label dim">CLI</span>
      <span className="line fit" title={`$ ${line}`}>
        $ {line}
      </span>
      {unprotected !== null && (
        <span className="guard fit error" title={unprotected}>
          {unprotected}
        </span>
      )}
      <span
        className={`result fit ${status.last.error === undefined || status.waiting !== null ? "dim" : "error"}`}
        title={result}
      >
        {result}
      </span>
      <span className="spacer" />
      <JobProgress job={status.job} cancel={cancelJob} />
      {broken !== null && (
        <OpButton
          operation="assets_open"
          className="recovery-mark"
          title={tooltipOf("assets_open")}
          onClick={() => {
            showAssets(true);
          }}
        >
          {broken}
        </OpButton>
      )}
      {leftover !== null && (
        <OpButton
          operation="recovery_open"
          className="recovery-mark"
          title={tooltipOf("recovery_open")}
          onClick={showRecovery}
        >
          {leftover}
        </OpButton>
      )}
      <OpButton
        operation="shortcuts"
        className="keys-button"
        aria-label="ショートカットの一覧"
        title={tooltipOf("shortcuts")}
        onClick={() => {
          showShortcuts(true);
        }}
      >
        Keys
      </OpButton>
      <OpButton
        operation="preferences"
        className={`audio-state ${isSilent(audio.status) ? "silent" : ""}`}
        aria-label="音声の設定"
        aria-expanded={preferences}
        title={stateText(audio.status, audio.statusError)}
        onClick={() => {
          showPreferences(!preferences);
        }}
      >
        {indicatorText(audio.status)}
      </OpButton>
    </footer>
  );
}
