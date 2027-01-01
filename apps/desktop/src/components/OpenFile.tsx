import { fileName } from "../logic/cli";
import type { View } from "../types";

/** 開いているファイルの名前と、保存していない変更があるしるし。 */
export const OpenFile = ({ view }: { view: View }) => (
  <div className="file" title={view.path ?? "まだ保存していないプロジェクト"}>
    <strong className="fit">{view.path === null ? "未保存" : fileName(view.path)}</strong>
    {view.dirty && (
      <span className="unsaved" aria-label="保存していない変更があります">
        ●
      </span>
    )}
  </div>
);
