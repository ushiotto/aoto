// 前の起動の作業を取り戻す依頼が断られたとき、ファイルを見ずに取り戻す道を出すか。
import type { DiskRefusal, Recoverable, View } from "../types";
import type { Delivery } from "./outbox";

/** ファイルと合わない (`unread` があれば、その理由で見られない) 作業を、それでも取り戻すかを確かめる段。 */
export interface Mismatch {
  phase: "mismatch";
  entry: Recoverable;
  seen: View;
  unread: DiskRefusal | null;
}

/** ファイルと合わないという断りなら null、ファイルを見られないなら、その理由。ほかの答えなら undefined。 */
export function unreadIn(delivery: Delivery): DiskRefusal | null | undefined {
  if (!delivery.sent || delivery.outcome.ok) return undefined;
  const { refusal } = delivery.outcome;
  if (refusal.kind === "conflict") return null;
  return refusal.app?.name === "project_not_read" ? refusal.app.of.why : undefined;
}
