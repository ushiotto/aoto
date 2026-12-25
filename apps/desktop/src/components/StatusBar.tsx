import { statusLine, statusText, type SessionState } from "../logic/session";

/** 下の帯: 最後の操作 (答えを待っているあいだは、その依頼) と同じ意味の CLI コマンドと、その結果。 */
export function StatusBar({ status }: { status: Pick<SessionState, "last" | "waiting"> }) {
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
    </footer>
  );
}
