// スクリーンショット用のビルドで、src/api.ts の代わりに読み込まれる (visual/vite.config.ts)。
// モデルは持たない: 送られた Command が台本 (window.aotoStage.steps) の次の手なら、台本に書いてある結果を返す。
// 結果は Rust のモデルが作ったもの (crates/aoto-harness/tests/gui_scripts.rs)。
import type * as Api from "../src/api";
import type { Command, View } from "../src/types";
import type { Stage } from "./stage";

function stage(): Stage {
  const current = window.aotoStage;
  if (!current) throw new Error("window.aotoStage がありません。visual/app.ts の open() でページを開いてください。");
  return current;
}

/** 項目の順によらず、同じ Command か。 */
function sameCommand(a: Command, b: Command): boolean {
  const others: Record<string, unknown> = b;
  const fields = Object.entries(a);
  return fields.length === Object.keys(b).length && fields.every(([key, value]) => others[key] === value);
}

/** アプリ本体 (Tauri) と同じく、失敗は文字列で伝える。 */
const refuse = (message: string) =>
  // oxlint-disable-next-line typescript/prefer-promise-reject-errors -- Tauri の invoke は Rust 側のエラー文を文字列のまま reject する。画面はそれを表示するので、同じ形で返す
  Promise.reject<View>(message);

const fake: typeof Api = {
  onExternalChange: () => () => {},
  getView: () => Promise.resolve(stage().view),

  dispatch(command, gesture) {
    const current = stage();
    current.received.push(gesture === undefined ? { op: "dispatch", command } : { op: "dispatch", command, gesture });
    if (current.lenient) return Promise.resolve(current.view);
    const [next] = current.steps;
    if (!next || !sameCommand(next.command, command)) {
      return refuse(
        `台本に無い Command です: ${JSON.stringify(command)} (次の手: ${JSON.stringify(next?.command ?? null)})。crates/aoto-harness/tests/gui_scripts.rs の台本に足して scripts/update-visual.sh を実行してください。`,
      );
    }
    current.steps.shift();
    if ("error" in next) return refuse(next.error);
    // 再生 (起動・停止) は project の revision を進めず、未保存にもしない。
    const edited = next.revision !== current.view.revision;
    current.view = {
      ...current.view,
      project: next.project,
      revision: next.revision,
      runtime: next.runtime,
      dirty: current.view.dirty || edited,
    };
    return Promise.resolve(current.view);
  },

  file(request) {
    const current = stage();
    current.received.push(request);
    if (current.lenient) return Promise.resolve(current.view);
    if (request.op !== "save") return refuse(`台本に無い依頼です: ${request.op}`);
    current.view = { ...current.view, path: request.path ?? current.view.path, dirty: false };
    return Promise.resolve(current.view);
  },

  pickFileToOpen: () => Promise.resolve("/Users/demo/Music/other.aoto"),
  pickFileToSave: (current) => Promise.resolve(current ?? "/Users/demo/Music/untitled.aoto"),
  confirmDiscard: () => Promise.resolve(true),
};

export const { onExternalChange, getView, dispatch, file, pickFileToOpen, pickFileToSave, confirmDiscard } = fake;
