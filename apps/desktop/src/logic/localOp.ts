// 部品が引き受ける、画面だけの操作の名前。

export const LOCAL_OPS = [
  "cancel",
  "commit",
  "edit",
  "next",
  "previous",
  "next_page",
  "previous_page",
  "extend_next",
  "extend_previous",
  "select_all",
  "play",
  "stop",
  "zoom_in",
  "zoom_out",
  "zoom_whole",
] as const;

/**
 * 部品が引き受ける操作 (src/hooks/useKeyTarget.ts で宣言する): やめる、確定する、書き換えを始める、並んだものの隣か、1 ページ先・前を選ぶ (`extend` は、
 * そこまでを選ぶ)、すべて選ぶ、選んでいるものを鳴らす・止める、波形を拡大・縮小する・全体に戻す。
 */
export type LocalOp = (typeof LOCAL_OPS)[number];
