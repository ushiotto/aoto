// 起動のときに開き直せなかった、前回のプロジェクト (View.not_reopened) の言い方。
import type { NotReopened, View, WhyNotReopened } from "../types";

function reasonOf(why: WhyNotReopened): string {
  switch (why.kind) {
    case "missing":
      return "ファイルがありません";
    case "unreadable":
      return `読めません (${why.detail})`;
    case "interrupted":
      return "前に、開いている途中で終わりました。続けて落ちないように、開いていません";
    case "edited":
      return "先に編集が始まっていたので、そちらを残しました";
    case "unmarked":
      return `開く準備を書き留められません (${why.detail})`;
    default:
      return why satisfies never;
  }
}

const nameOf = ({ path }: NotReopened): string => path.slice(path.lastIndexOf("/") + 1);

/**
 * 下の帯に出す断り。なければ null。同じファイルの、保存していない作業が残っているあいだは出さない: そちらを取り戻すかは、
 * ダイアログが尋ねる。1 つのファイルについて、2 か所で違うことを言わない。
 */
export function reopeningNote(view: View): string | null {
  const note = view.not_reopened;
  if (note === undefined) return null;
  if ((view.recovery ?? []).some(({ path }) => path === note.path)) return null;
  return `前回の「${nameOf(note)}」を開いていません: ${reasonOf(note.why)} — ${note.path}`;
}
