// キーの割り当ての、小さな写し。アプリ役 (src/test/keyRole.ts) と、スクリーンショットの偽のアプリ (visual/fakeKeys.ts) が使う。
// 決まりは、本物 (crates/aoto-file/src/keys/) のうち、画面の道を通すのに要るものだけ。
import { OPERATIONS } from "../logic/keymap";
import { keyRegister } from "../logic/keyRegister";
import type { KeyHolder, KeyLost, KeyReport, KeyRow, Refusal, Request } from "../types";

/** どの操作も、`own` に書いたもののほかは既定のキー。 */
export function keyReport(
  own: Readonly<Record<string, string[]>> = {},
  more: Partial<KeyReport> = {},
  lost: Readonly<Record<string, KeyLost[]>> = {},
): KeyReport {
  const operations = keyRegister(OPERATIONS).map(({ id, label, keys, areas, fixed }): KeyRow => {
    const row = { operation: id, label, keys: own[id] ?? keys, default: keys, areas: [...areas], lost: lost[id] ?? [] };
    return Object.assign(row, fixed === undefined ? {} : { fixed });
  });
  return { path: "/Users/me/keys.json", operations, ...more };
}

const refused = (reason: NonNullable<Refusal["app"]>): Refusal => ({
  kind: "rejected",
  message: "refused",
  app: reason,
});

const overlap = (a: KeyRow, b: KeyRow) =>
  a.areas.some((area) => area === "global" || b.areas.includes(area)) || b.areas.includes("global");

function holdersOf(report: KeyReport, row: KeyRow, key: string): KeyHolder[] {
  return report.operations
    .filter((other) => other !== row && other.keys.includes(key) && overlap(row, other))
    .map(({ operation, label, fixed }) =>
      Object.assign({ operation, label, area: "global" }, fixed === undefined ? {} : { fixed }),
    );
}

/** `operation` のキーを `keys` にする。`take` なら、ほかの持ち主から外す。 */
function put(report: KeyReport, operation: string, keys: string[], take: boolean): KeyReport | Refusal {
  const row = report.operations.find((own) => own.operation === operation);
  if (row === undefined) return { kind: "rejected", message: `no operation ${operation}` };
  const taken = keys
    .map((key) => ({ key, holders: holdersOf(report, row, key) }))
    .find(({ holders }) => holders.length > 0);
  if (taken !== undefined && !take) return refused({ name: "key_taken", of: taken });
  const free = (other: KeyRow): KeyRow =>
    other === row
      ? { ...row, keys }
      : { ...other, keys: other.keys.filter((key) => !overlap(row, other) || !keys.includes(key)) };
  return { ...report, operations: report.operations.map((other) => free(other)) };
}

/** 割り当てが `report` のときの、キーを替える依頼への答え: そのあとの割り当てか、断り。 */
export function keysAfter(
  report: KeyReport,
  request: Extract<Request, { op: "keys_set" | "keys_reset" }>,
): KeyReport | Refusal {
  if (request.op === "keys_set") return put(report, request.operation, request.keys, request.take === true);
  const { operation } = request;
  if (operation === null) return keyReport();
  const row = report.operations.find((own) => own.operation === operation);
  return put(report, operation, row?.default ?? [], request.take === true);
}
