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
  "line_back",
  "line_next",
  "at_once",
  "toggle_line",
  "pick_back",
  "pick_next",
  "pick_up",
  "pick_down",
  "remove",
  "duplicate",
  "split",
  "move_back",
  "move_next",
  "move_up",
  "move_down",
  "start_back",
  "start_next",
  "end_back",
  "end_next",
] as const;

/**
 * 部品が引き受ける操作 (src/hooks/useKeyTarget.ts で宣言する): やめる、確定する、書き換えを始める、並んだものの隣か、1 ページ先・前を選ぶ (`extend` は、
 * そこまでを選ぶ)、すべて選ぶ、選んでいるものを鳴らす・止める、波形を拡大・縮小する・全体に戻す、再生位置を前・次の線へ移す、ボタンのすることを、境界を待たずにする、線の欄を開け閉めする、選ぶ配置を隣へ移す、選んでいるものを消す・複製する・分ける・動かす・端を引く。
 */
export type LocalOp = (typeof LOCAL_OPS)[number];
