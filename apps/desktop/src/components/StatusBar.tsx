import type { ComponentProps } from "react";
import { assetMark } from "../logic/assets";
import { tooltipOf } from "../logic/keyHelp";
import { recoveryMark } from "../logic/recoveryDialog";
import { statusLine, statusText, statusTitle, type SessionState } from "../logic/report";
import type { JobId } from "../types";
import { JobProgress } from "./JobProgress";
import { Notices } from "./Notices";
import { OpButton } from "./OpButton";
import { StatusButtons } from "./StatusButtons";

interface Props extends Omit<ComponentProps<typeof StatusButtons>, "browser"> {
  /** 最後の操作と、いまの表示 (保存していない編集が書き留められているかを、ここから読む)。 */
  status: Pick<SessionState, "last" | "waiting" | "view" | "told" | "job" | "scan" | "browser" | "checked">;
  /** 帯に出ている、バウンスの結果。 */
  bounced: ComponentProps<typeof Notices>["bounced"];
  /** 前の起動が残した、保存していない作業の一覧を出す。 */
  showRecovery: () => void;
  /** 音声ファイルの一覧を出す。 */
  showAssets: (open: boolean) => void;
  /** 進んでいる仕事をやめる。 */
  cancelJob: (job: JobId) => void;
}

/**
 * 下の帯: 最後の操作 (答えを待っているあいだは、その依頼) と同じ意味の CLI コマンドと、その結果。
 * 仕事 (音声ファイルの取り込みなど。音の書き出しは、1 つ上の帯 `ExportBar`) が進んでいるあいだは、進み具合と、やめるボタンも出す。音のフォルダの確認は、音を探す欄が閉じているときに。
 * つまみの動きをエンベロープに書かなかったら、その理由も出す。
 * 右の端は、使えない音声ファイルのしるし (あるときだけ。押すと、一覧が出る)、前の起動が残した作業のしるし (あるときだけ。押すと、一覧が出る)、音を書き出すボタン、音を探す欄を開くボタン、ショートカットの一覧を開くボタンと、音声の状態 (押すと、設定の欄が開く)。
 */
export function StatusBar({ status, bounced, showRecovery, showAssets, cancelJob, ...buttons }: Props) {
  const line = statusLine(status);
  const result = statusText(status);
  const broken = assetMark(status.view, status.checked);
  const leftover = recoveryMark(status.view);
  return (
    <footer className="status">
      <span className="label dim">CLI</span>
      <span className="line fit" title={`$ ${line}`}>
        $ {line}
      </span>
      <Notices status={status} bounced={bounced} />
      <span
        className={`result fit ${status.last.error === undefined || status.waiting !== null ? "dim" : "error"}`}
        title={statusTitle(status)}
      >
        {result}
      </span>
      <span className="spacer" />
      <JobProgress job={status.job} cancel={cancelJob} />
      <JobProgress job={status.browser ? null : status.scan} cancel={cancelJob} />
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
      <StatusButtons browser={status.browser} {...buttons} />
    </footer>
  );
}
