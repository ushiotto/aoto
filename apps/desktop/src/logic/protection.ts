// 保存していない編集が書き留められているかの、画面での言い方。
import type { Protection } from "../types";

/**
 * 保存していない編集が書き留められていないときに、下の帯に出す文と、その理由。書き留められていれば null。
 * 理由 (アプリが言う文) は、そのまま出す。
 */
export function protectionNotice(protection: Protection): { text: string; reason: string } | null {
  switch (protection.state) {
    case "protected":
      return null;
    case "degraded":
      return { text: "未保存の編集を記録できていません", reason: protection.reason };
    case "off":
      return { text: "未保存の編集は記録されません", reason: protection.reason };
    default:
      return protection satisfies never;
  }
}
