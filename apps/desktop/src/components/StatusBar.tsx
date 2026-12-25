import { indicatorText, isSilent, stateText, type AudioSeen } from "../logic/audio";
import { tooltipOf } from "../logic/keyHelp";
import { statusLine, statusText, type SessionState } from "../logic/session";

interface Props {
  status: Pick<SessionState, "last" | "waiting">;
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
  return (
    <footer className="status">
      <span className="label dim">CLI</span>
      <span className="line fit" title={`$ ${line}`}>
        $ {line}
      </span>
      <span
        className={`result fit ${status.last.error === undefined || status.waiting !== null ? "dim" : "error"}`}
        title={result}
      >
        {result}
      </span>
      <span className="spacer" />
      <button
        className="keys-button"
        aria-label="ショートカットの一覧"
        title={tooltipOf("shortcuts")}
        onClick={() => {
          showShortcuts(true);
        }}
      >
        Keys
      </button>
      <button
        className={`audio-state ${isSilent(audio.status) ? "silent" : ""}`}
        aria-label="音声の設定"
        aria-expanded={preferences}
        title={stateText(audio.status, audio.statusError)}
        onClick={() => {
          showPreferences(!preferences);
        }}
      >
        {indicatorText(audio.status)}
      </button>
    </footer>
  );
}
