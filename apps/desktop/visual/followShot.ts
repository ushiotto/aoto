// フォローアクションの状態を撮る 1 枚 (visual/shots.ts の一覧に入る)。
import type { Shot } from "./shots";

export const FOLLOW_SHOT: Shot = {
  name: "follow",
  shows:
    "フォローアクション: 起動した Bass の 2 つめから 3 つめへ移って鳴っている。欄を開いてあり、スロットに印が出ている",
  script: "follow",
  clicks: ["Bass シーン2 Reese A"],
  last: "フォローアクション",
};
