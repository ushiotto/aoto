import { indicatorText, isSilent, stateText } from "../logic/audio";
import { statusLine, statusText, type SessionState } from "../logic/session";
import type { AudioStatus } from "../types";

interface Props {
  status: Pick<SessionState, "last" | "waiting">;
  audio: AudioStatus | null;
  /** 音声の設定の欄を開いているか。 */
  preferences: boolean;
  showPreferences: (open: boolean) => void;
}

/**
 * 下の帯: 最後の操作 (答えを待っているあいだは、その依頼) と同じ意味の CLI コマンドと、その結果。
 * 右の端は、音声の状態 (押すと、設定の欄が開く)。
 */
export function StatusBar({ status, audio, preferences, showPreferences }: Props) {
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
        className={`audio-state ${isSilent(audio) ? "silent" : ""}`}
        aria-label="音声の設定"
        aria-expanded={preferences}
        title={stateText(audio)}
        onClick={() => {
          showPreferences(!preferences);
        }}
      >
        {indicatorText(audio)}
      </button>
    </footer>
  );
}
