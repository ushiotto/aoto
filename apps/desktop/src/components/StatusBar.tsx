import { statusText, type LastRun } from "../logic/session";

/** 下の帯: 最後の操作と同じ意味の CLI コマンドと、その結果。 */
export function StatusBar({ last }: { last: LastRun }) {
  return (
    <footer className="status">
      <span className="dim">CLI</span>
      <span>$ {last.line}</span>
      <span className={last.error === undefined ? "dim" : "error"}>{statusText(last)}</span>
    </footer>
  );
}
