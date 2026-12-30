// プリセットの欄の中でしていること (名前を打つ、尋ねる) と、アプリがしたことの言葉。React にも Tauri にも依存しない。
import type { LeftSound, PresetDone, PresetEntry, PresetReport } from "../types";
import type { DialogOperations, DialogView } from "./closeDialog";
import { isFactory, shownName } from "./presetName";
import { contentsOf } from "./presetRows";
import type { SeenPreset } from "./presets";
import { formatBytes } from "./recoveryDialog";

/** 一覧で見た 1 つについて、していること。`what` は、何が入っているか。 */
type About<Do extends string> = { do: Do; what: string } & SeenPreset;
/** 尋ねていること (置き換え・削除)。 */
export type PresetQuestion = About<"replace"> | About<"delete">;
/** 欄の中でしていること: 名前を打っている (保存・名前の変更) か、尋ねている。 */
export type PresetStep = { do: "name" } | About<"rename"> | PresetQuestion;

const entryOf = (list: PresetReport | null, name: string): PresetEntry | undefined =>
  list?.presets?.find((entry) => entry.name === name);

/** `name` のプリセットの、名前の変更か削除を始める。触れないものなら null。 */
export function stepOn(what: "rename" | "delete", name: string, list: PresetReport): PresetStep | null {
  const entry = entryOf(list, name);
  return entry?.seen === undefined ? null : { do: what, name, seen: entry.seen, what: contentsOf(entry) };
}

/** 始めたときのプリセットが、そのまま残っているか。替わっていたら (ライブラリごと、も)、続きは別のものについてのことになる。 */
export function stillThere(held: PresetStep, list: PresetReport | null): PresetStep | null {
  if (held.do === "name") return held;
  return entryOf(list, held.name)?.seen === held.seen ? held : null;
}

/**
 * 打った名前で保存するときに、すること: そのまま送る (null)、置き換えてよいかを尋ねる、できない理由を言う (文)。
 * 名前に使えるか、大文字と小文字だけが違う名前がないかは、アプリが確かめて断る。
 */
export function beforeSaving(name: string, list: PresetReport | null): PresetStep | string | null {
  const shown = shownName(name);
  if (isFactory(name)) return `「${shown}」は、aoto に入っているものの名前です。別の名前にしてください`;
  const entry = entryOf(list, name);
  if (entry === undefined) return null;
  if (entry.seen !== undefined) return { do: "replace", name, seen: entry.seen, what: contentsOf(entry) };
  const why = entry.state === "newer" ? "新しい aoto のもの" : "読めないもの";
  return `もう「${shown}」があり、${why}なので、置き換えられません。別の名前にしてください`;
}

type Answer = "back" | "go";

/** 置き換える・消す前の確認。既定 (Enter) は、何も失わない「戻る」。 */
export const askOf = (step: PresetQuestion): DialogView<Answer> => ({
  title: step.do === "replace" ? "このプリセットを置き換えますか?" : "このプリセットを消しますか?",
  lines: [
    shownName(step.name),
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
function leftText([first, ...more]: readonly LeftSound[]): string[] {
  if (first === undefined) return [];
  const bytes = more.reduce((sum, own) => sum + own.bytes, first.bytes);
  const what = more.length === 0 ? first.file : `${more.length + 1} 個`;
  const left = `使っていた音は、ライブラリに残っています (${what}、${formatBytes(bytes)})。`;
  // どの音についても、アプリが見たプリセットは同じ。
  return first.state === "unused"
    ? [`${left}ほかに使うプリセットはありません`]
    : [`${left}読めないプリセットがあるので、ほかで使っているかは分かりません`];
}

/** アプリがしたことの言葉。1 つめが、したこと。続くのは、知っておくこと。`changed` は、文書が変わったか。 */
export function doneTexts(done: PresetDone, changed = true): string[] {
  switch (done.did) {
    case "saved": {
      const { lfo_targets_left_out: left = 0, pad_chains_left_out: chains = 0 } = done;
      return [
        `「${shownName(done.name)}」を保存しました`,
        ...(done.key_left_out ? ["コンプレッサーの鍵 (ほかのトラック) は、入れていません"] : []),
        ...(left > 0 ? [`LFO が動かす先のうち ${left} 個は、入れていません`] : []),
        ...(chains > 0 ? [`パッド ${chains} 枚の出るチェーンは、入れていません (ラックごと保存すると入ります)`] : []),
      ];
    }
    case "loaded": {
      const { envelopes_removed: envelopes = 0, lfo_targets_removed: pulls = 0 } = done;
      const name = shownName(done.name);
      return [
        changed
          ? `「${name}」を当てました`
          : `「${name}」は、いまの設定と同じです。何も変わっていません (Undo する段も増えていません)`,
        ...(envelopes > 0
          ? [`入れ替わったデバイスを動かすエンベロープが ${envelopes} 本、クリップから消えました (Undo で戻ります)`]
          : []),
        ...(pulls > 0 ? [`入れ替わったデバイスの値 ${pulls} 個を、LFO が動かさなくなりました (Undo で戻ります)`] : []),
        ...(done.key_left_out ? ["コンプレッサーの鍵は入っていません。要るなら、選び直してください"] : []),
      ];
    }
    case "renamed":
      return [`「${shownName(done.from)}」を「${shownName(done.to)}」にしました`];
    case "deleted":
      return [`「${shownName(done.name)}」を消しました`, ...leftText(done.left_sounds ?? [])];
    case "folder_set":
      return ["ライブラリのフォルダを替えました。中身は動かしていません"];
    default:
      return done satisfies never;
  }
}
