import { indicatorText, isSilent, stateText, type AudioSeen } from "../logic/audio";
import { tooltipOf } from "../logic/keyHelp";
import { protectionNotice } from "../logic/protection";
import { statusLine, statusText, type SessionState } from "../logic/session";
import { OpButton } from "./OpButton";

interface Props {
  /** 最後の操作と、いまの表示 (保存していない編集が書き留められているかを、ここから読む)。 */
  status: Pick<SessionState, "last" | "waiting" | "view">;
  /** 音声の状態 (まだ読めていなければ、読めなかった理由)。 */
  audio: Pick<AudioSeen, "status" | "statusError">;
  /** 音声の設定の欄を開いているか。 */
  preferences: boolean;
  showPreferences: (open: boolean) => void;
  showShortcuts: (open: boolean) => void;
}

/**
 * 下の帯: 最後の操作 (答えを待っているあいだは、その依頼) と同じ意味の CLI コマンドと、その結果。
 * 右の端は、ショートカットの一覧を開くボタンと、音声の状態 (押すと、設定の欄が開く)。
 */
export function StatusBar({ status, audio, preferences, showPreferences, showShortcuts }: Props) {
  const line = statusLine(status);
  const result = statusText(status);
  // 保存していない編集が書き留められていないあいだは、そのことを出し続ける (書き留められていれば、何も出さない)。
  const unprotected = status.view === null ? null : protectionNotice(status.view.protection);
  return (
    <footer className="status">
      <span className="label dim">CLI</span>
      <span className="line fit" title={`$ ${line}`}>
        $ {line}
      </span>
      {unprotected !== null && (
        <span className="guard fit error" title={`${unprotected.text}: ${unprotected.reason}`}>
          {unprotected.text}
        </span>
      )}
      <span
        className={`result fit ${status.last.error === undefined || status.waiting !== null ? "dim" : "error"}`}
        title={result}
      >
        {result}
      </span>
      <span className="spacer" />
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
