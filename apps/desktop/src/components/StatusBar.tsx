import { statusText, type LastRun } from "../logic/session";

/** 下の帯: 最後の操作と同じ意味の CLI コマンドと、その結果。 */
export function StatusBar({ last }: { last: LastRun }) {
  return (
    <footer className="status">
      <span className="label dim">CLI</span>
      <span className="line fit" title={`$ ${last.line}`}>
        $ {last.line}
      </span>
      <span className={`result fit ${last.error === undefined ? "dim" : "error"}`} title={statusText(last)}>
        {statusText(last)}
      </span>
    </footer>
  );
}
