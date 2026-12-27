// 自分の欄を持つものの行を 1 つに: エンベロープ、ワープ、LFO、音を探す欄。
import { LANES } from "./keylessLane";
import { BROWSER, BROWSER_KEYS } from "./keymapBrowser";
import { LANE_KEYS } from "./keymapLane";
import { LFO_KEYS, LFOS } from "./keymapLfo";
import { WARP, WARP_KEYS } from "./keymapWarp";

/** キーのある行。 */
export const PART_KEYS = [...LANE_KEYS, ...WARP_KEYS, ...LFO_KEYS, ...BROWSER_KEYS] as const;
/** キーのない行。 */
export const PARTS = [...LANES, ...WARP, ...LFOS, ...BROWSER] as const;
