// 部品が名乗るもの: キーの効く場所と、引き受ける、画面だけの操作。

/** キーが効く場所。フォーカスのある要素が、どの欄の中にあるかで決まる (src/logic/keyFocus.ts)。 */
export type Area =
  | "global"
  | "grid"
  | "track"
  | "scene"
  | "song"
  | "roll"
  | "velocity"
  | "clip"
  | "lane"
  | "line"
  | "warp"
  | "slice"
  | "table"
  | "lfo"
  | "browser"
  | "pads"
  | "chain"
  | "dialog";

/** 部品が名乗れる場所。 */
export type Declarable = Exclude<Area, "global">;

/** 属性に書かれた文字が、場所の名前か。 */
export const isArea = (name: string | null): name is Declarable =>
  name === "grid" ||
  name === "track" ||
  name === "scene" ||
  name === "song" ||
  name === "roll" ||
  name === "velocity" ||
  name === "clip" ||
  name === "lane" ||
  name === "line" ||
  name === "warp" ||
  name === "slice" ||
  name === "table" ||
  name === "browser" ||
  name === "pads" ||
  name === "lfo" ||
  name === "chain" ||
  name === "dialog";

/** 開いているクリップの欄の中か。 */
export const inRoll = (area: Area): boolean =>
  area === "roll" || area === "velocity" || area === "clip" || area === "lane" || area === "warp" || area === "slice";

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
  "half_back",
  "half_next",
  "line_back",
  "line_next",
  "at_once",
  "toggle_line",
  "pick_back",
  "pick_next",
  "pick_up",
  "pick_down",
  "remove",
  "insert",
  "duplicate",
  "split",
  "move_back",
  "move_next",
  "move_up",
  "move_down",
  "fine_back",
  "fine_next",
  "hop_back",
  "hop_next",
  "start_back",
  "start_next",
  "end_back",
  "end_next",
  "fade_in_back",
  "fade_in_next",
  "fade_out_back",
  "fade_out_next",
  "time_insert",
  "time_remove",
] as const;

/**
 * 部品が引き受ける操作 (src/hooks/useKeyTarget.ts で宣言する): やめる、確定する、書き換えを始める、並んだものの隣か、1 ページ先・前を選ぶ (`extend` は、
 * そこまでを選ぶ)、すべて選ぶ、選んでいるものを鳴らす・止める、波形を拡大・縮小する・全体に戻す、再生位置を前・次の線へ移す、ボタンのすることを、境界を待たずにする、線の欄を開け閉めする、選ぶ配置を隣へ移す、選んでいるものを消す・複製する・すぐ下に挿す・分ける・動かす (細かくも、次の打音の頭へも)・端を引く・フェードの切れ目を動かす、曲の時間を入れる・抜く。
 */
export type LocalOp = (typeof LOCAL_OPS)[number];

/**
 * 画面のボタンを探す広さ: フォーカスのあるデバイス・ラックの中、フォーカスのある場所の中、窓の全体。ボタンは、操作の名前 (`data-operation`) で探し、
 * ちょうど 1 つあって、押せるときだけ押す (src/hooks/useKeyboard.ts)。
 */
export type Within = "owner" | "area" | "window";
