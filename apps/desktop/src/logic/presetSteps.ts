// プリセットの欄の中でしていること (名前を打つ、尋ねる) と、アプリがしたことの言葉。React にも Tauri にも依存しない。
import type { PresetDone, PresetEntry, PresetReport } from "../types";
import type { DialogOperations, DialogView } from "./closeDialog";
import { contentsOf, isFactory, labelOf, readable } from "./presetRows";
import { formatBytes } from "./recoveryDialog";

/** 欄の中でしていること: 名前を打っている (保存・名前の変更) か、尋ねている (置き換え・削除)。 */
export type PresetStep =
  | { do: "name" }
  | { do: "rename"; name: string; what: string }
  | { do: "replace"; name: string; what: string }
  | { do: "delete"; name: string; what: string };

const entryOf = (list: PresetReport | null, name: string): PresetEntry | undefined =>
  list?.presets?.find((entry) => entry.name === name);

/** `name` のプリセットの、名前の変更か削除を始める。触れないものなら null。 */
export function stepOn(what: "rename" | "delete", name: string, list: PresetReport): PresetStep | null {
  const entry = entryOf(list, name);
  return entry === undefined || isFactory(name) || !readable(entry)
    ? null
    : { do: what, name, what: contentsOf(entry) };
}

/** 始めたときのプリセットが、同じ中身で残っているか。替わっていたら、続きは別のものについてのことになる。 */
export function stillThere(held: PresetStep, list: PresetReport | null): PresetStep | null {
  if (held.do === "name") return held;
  const entry = entryOf(list, held.name);
  return entry !== undefined && readable(entry) && contentsOf(entry) === held.what ? held : null;
}

/**
 * 打った名前で保存するときに、すること: そのまま送る (null)、置き換えてよいかを尋ねる、できない理由を言う (文)。
 * 名前に使えるか、大文字と小文字だけが違う名前がないかは、アプリが確かめて断る。
 */
export function beforeSaving(name: string, list: PresetReport | null): PresetStep | string | null {
  if (isFactory(name)) return `「${name}」は、aoto に入っているものの名前です。別の名前にしてください`;
  const entry = entryOf(list, name);
  if (entry === undefined) return null;
  if (readable(entry)) return { do: "replace", name, what: contentsOf(entry) };
  const why = entry.state === "newer" ? "新しい aoto のもの" : "読めないもの";
  return `もう「${name}」があり、${why}なので、置き換えられません。別の名前にしてください`;
}

type Answer = "back" | "go";

/** 置き換える・消す前の確認。既定 (Enter) は、何も失わない「戻る」。 */
export const askOf = (step: Extract<PresetStep, { do: "replace" | "delete" }>): DialogView<Answer> => ({
  title: step.do === "replace" ? "このプリセットを置き換えますか?" : "このプリセットを消しますか?",
  lines: [
    step.name,
    step.what,
    step.do === "replace"
      ? "ライブラリにある中身が、いまの設定に替わります。元には戻せません。"
      : "ライブラリから消します。元には戻せません。もう当てたチェーンは変わりません。",
  ],
  error: null,
  buttons: [
    { choice: "back", label: "戻る", primary: true },
    { choice: "go", label: step.do === "replace" ? "置き換える" : "消す", primary: false },
  ],
  escape: "back",
});

export const ASK_OPERATIONS: Readonly<Record<"replace" | "delete", DialogOperations<Answer>>> = {
  replace: { back: "cancel", go: "preset_save" },
  delete: { back: "cancel", go: "preset_delete" },
};

/** 残した音についての言葉。 */
const leftText = ({
  file,
  bytes,
  state,
}: NonNullable<Extract<PresetDone, { did: "deleted" }>["left_sound"]>): string =>
  state === "unused"
    ? `使っていた音は、ライブラリに残っています (${file}、${formatBytes(bytes)})。ほかに使うプリセットはありません`
    : `使っていた音は、ライブラリに残っています (${file}、${formatBytes(bytes)})。読めないプリセットがあるので、ほかで使っているかは分かりません`;

/** アプリがしたことの言葉。1 つめが、したこと。続くのは、知っておくこと。 */
export function doneTexts(done: PresetDone): string[] {
  switch (done.did) {
    case "saved":
      return [
        `「${done.name}」を保存しました`,
        ...(done.key_left_out ? ["コンプレッサーの鍵 (ほかのトラック) は、入れていません"] : []),
      ];
    case "loaded": {
      const { envelopes_removed: envelopes = 0 } = done;
      return [
        `「${labelOf(done.name)}」を当てました`,
        ...(envelopes > 0
          ? [`入れ替わったデバイスを動かすエンベロープが ${envelopes} 本、クリップから消えました (Undo で戻ります)`]
          : []),
        ...(done.key_left_out ? ["コンプレッサーの鍵は入っていません。要るなら、選び直してください"] : []),
      ];
    }
    case "renamed":
      return [`「${done.from}」を「${done.to}」にしました`];
    case "deleted":
      return [`「${done.name}」を消しました`, ...(done.left_sound === undefined ? [] : [leftText(done.left_sound)])];
    case "folder_set":
      return ["ライブラリのフォルダを替えました。中身は動かしていません"];
    default:
      return done satisfies never;
  }
}
