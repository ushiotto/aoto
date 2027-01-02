// ショートカットの一覧で、操作のキーを替えること。押されたキーを文字にして頼み、断りから、次にできることを作る。付けてよいキーかを決めるのは、
// アプリ (crates/aoto-file/src/keys/)。
import type { KeyReport, KeyRow, Request } from "../types";
import { chordOf, isComposing, type Press } from "./chord";
import { keyName } from "./keyHelp";
import { keyText } from "./keyText";
import type { Delivery } from "./outbox";
import { whyNot } from "./refusal";

export type KeyRequest = Extract<Request, { op: "keys_set" | "keys_reset" }>;

/** 替えている操作。`operation` が null なら、すべてを既定に戻すかを尋ねている。 */
export interface Editing {
  operation: string | null;
  /** 押したキーを、いまのキーに足すか (足さなければ、入れ替える)。 */
  adds: boolean;
}

const HOLDS = new Set(["Shift", "Meta", "Alt", "Control", "CapsLock", "Fn", "Dead"]);
/** 欄を閉じるキーと、次のボタンへ移るキー。どちらも、どの操作にも付けられない。 */
const LEAVES = new Set(["Escape", "Tab"]);

/**
 * 押したキーの、文字での書き方。キーを選んだのではないもの (修飾キーだけ、変換中、欄から出るキー) なら null。
 * 使えない組 (Control、Option と文字) も、そのまま書く: 使えない理由は、アプリが答える。
 */
export function typedKey(press: Press): string | null {
  if (isComposing(press) || HOLDS.has(press.key) || LEAVES.has(press.key)) return null;
  // ブラウザの出来事の項目は、写し (`{ ...press }`) には入らない。1 つずつ読む。
  const { key, metaKey, shiftKey } = press;
  const chord = chordOf({ key, metaKey, shiftKey, ctrlKey: false, altKey: false, isComposing: false, repeat: false });
  if (chord === null) return null;
  const text = keyText(press.altKey ? { ...chord, alt: true } : chord);
  return press.ctrlKey ? `ctrl+${text}` : text;
}

/** 替える操作 `row` に、押したキー `key` を付ける依頼。 */
export const pressRequest = (row: KeyRow, key: string, adds: boolean): KeyRequest => ({
  op: "keys_set",
  operation: row.operation,
  keys: adds ? [...row.keys.filter((own) => own !== key), key] : [key],
});

export const clearRequest = (operation: string): KeyRequest => ({ op: "keys_set", operation, keys: [] });
export const resetRequest = (operation: string | null): KeyRequest => ({ op: "keys_reset", operation });

/** 通らなかった理由と、そこから 1 押しでできること。 */
export interface KeyRefusal {
  text: string;
  /** キーをいまの持ち主から外して付ける依頼と、ボタンの言葉。外せないか、ほかの理由なら null。 */
  way: { label: string; request: KeyRequest } | null;
}

export function refusalOf(request: KeyRequest, delivery: Delivery): KeyRefusal {
  const text = whyNot(delivery);
  const why = delivery.sent && !delivery.outcome.ok ? delivery.outcome.refusal.app : undefined;
  if (why?.name !== "key_taken" || why.of.holders.some(({ fixed }) => fixed !== undefined)) return { text, way: null };
  const from = why.of.holders.map(({ label }) => `「${label}」`).join("と");
  return { text, way: { label: `${from}から外して、ここに付ける`, request: { ...request, take: true } } };
}

const isSame = (a: readonly string[], b: readonly string[]) => a.join(" ") === b.join(" ");
export const isChanged = (row: KeyRow): boolean => !isSame(row.keys, row.default);

/** キーの並びを、画面の書き方で。 */
export const keysText = (keys: readonly string[]): string =>
  keys.length === 0 ? "キーなし" : keys.map((key) => keyName(key)).join(" / ");

/** 既定のキーが、ほかの操作に移っているときの言葉。 */
export const lostText = (row: KeyRow, report: KeyReport): string =>
  (row.lost ?? [])
    .map(({ key, to }) => {
      const label = report.operations.find(({ operation }) => operation === to)?.label ?? to;
      return `${keyName(key)} は「${label}」が使用中`;
    })
    .join("、");

/** 一覧の上にいつも出す: キーは、どこを押すかではなく、何の文字か (crates/aoto-file/src/keys/key.rs)。 */
export const BY_CHARACTER =
  "キーは、キーボードの場所ではなく、文字で決まります。JIS と US で場所の違う記号も、刻印の文字を押せば効きます。";

/** 一覧の上に出す、割り当て全体の知らせ。 */
export function keyNotes(report: KeyReport): string[] {
  const { unreadable, kept, skipped = [], path } = report;
  return [
    ...(unreadable === undefined
      ? []
      : [`キーの設定のファイル ${path} が読めないので、どの操作も既定のキーで動いています (${unreadable})`]),
    ...(kept === undefined ? [] : [`読めなかったファイルは、${kept} に残しました`]),
    ...skipped.map(({ operation, why }) => `設定ファイルの「${operation}」は使っていません (${why})`),
  ];
}

/** 既定に戻すものがあるか。 */
export const resets = (report: KeyReport): boolean =>
  report.unreadable !== undefined ||
  (report.skipped ?? []).length > 0 ||
  report.operations.some((row) => isChanged(row));
