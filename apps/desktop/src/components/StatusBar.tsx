import { protectionNotice, statusLine, statusText, type SessionState } from "../logic/session";

/** 下の帯: 最後の操作 (答えを待っているあいだは、その依頼) と同じ意味の CLI コマンドと、その結果。 */
export function StatusBar({ status }: { status: Pick<SessionState, "last" | "waiting" | "view"> }) {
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
    </footer>
  );
}
