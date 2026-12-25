// 保存していない編集が、アプリが落ちても取り戻せるように書き留められているか。その表示。
import type { Protection, ProtectionChange, View } from "../types";
import { isAsNewAs } from "./viewOrder";

/**
 * いまの守りの状態。ふつうは、出ている表示が運んできたもの。依頼なしで変わったという知らせ (`told`) が、
 * その表示と同じか、あとのものなら、知らせのほう。古い知らせは、あとの表示を上書きしない。
 */
export const protectionOf = (view: View, told: ProtectionChange | null): Protection =>
  told !== null && isAsNewAs(told, view) ? told.protection : view.protection;

/**
 * 画面に出す、いまの守りの文。下の帯も、前の起動の作業の一覧も、これを出す (別々に決めると、片方だけが古くなる)。
 */
export const currentNotice = ({ view, told }: { view: View | null; told: ProtectionChange | null }): string | null =>
  view === null ? null : protectionNotice(protectionOf(view, told));

/**
 * 保存していない編集が書き留められていないときに、下の帯に出す文 (理由つき)。書き留められていれば null。
 * 理由 (アプリが言う文) は、そのまま出す。
 */
export function protectionNotice(protection: Protection): string | null {
  switch (protection.state) {
    case "protected":
      return null;
    case "degraded":
      return `未保存の編集を記録できていません: ${protection.reason}`;
    case "off":
      return `未保存の編集は記録されません: ${protection.reason}`;
    default:
      return protection satisfies never;
  }
}
