import { useKeyNames } from "../hooks/useKeys";
import type { ReactNode } from "react";
import type { ExportNews } from "../logic/exportReport";
import type { OperationId } from "../logic/keymap";
import { OpButton } from "./OpButton";

interface Props extends ExportNews {
  /** 文の上に出す、全部の文字 (ファイルの場所など)。 */
  title: string;
  /** 片づけるボタンの操作と、読み上げる名前。 */
  close: { operation: OperationId; label: string };
  putAway: () => void;
  /** ほかのボタン。 */
  children?: ReactNode;
}

/** 終わった仕事 (書き出し、バウンス) の知らせ: 何ができたか、知っておくこと、気をつけることと、片づけるボタン。 */
export function JobNews({ text, notes, warnings, title, close, putAway, children }: Props) {
  const { tooltipOf } = useKeyNames();
  return (
    <>
      <output className="export-told">
        <span className="fit" title={title}>
          {text}
        </span>
        {notes.map((note) => (
          <span key={note} className="dim">
            {note}
          </span>
        ))}
        {warnings.map((warning) => (
          <span key={warning} className="error">
            {warning}
          </span>
        ))}
      </output>
      {children}
      <OpButton
        operation={close.operation}
        aria-label={close.label}
        title={tooltipOf(close.operation)}
        onClick={putAway}
      >
        ×
      </OpButton>
    </>
  );
}
