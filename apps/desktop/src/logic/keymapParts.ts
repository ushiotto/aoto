// 欄 1 つの中だけで効くキー (src/logic/keymap.ts の表の一部) を、欄の順に並べたもの。
import { BROWSER_KEYS } from "./keymapBrowser";
import { LANE_KEYS } from "./keymapLane";
import { WARP_KEYS } from "./keymapWarp";

export const PART_KEYS = [...LANE_KEYS, ...WARP_KEYS, ...BROWSER_KEYS] as const;
