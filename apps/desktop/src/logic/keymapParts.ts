// 自分の欄を持つものの行を 1 つに: エンベロープ、ワープと波形、LFO。
import { LANES } from "./keylessLane";
import { LANE_KEYS } from "./keymapLane";
import { LFO_KEYS, LFOS } from "./keymapLfo";
import { WARP, WARP_KEYS } from "./keymapWarp";
import { WAVES } from "./keymapWave";

/** キーのある行。 */
export const PART_KEYS = [...LANE_KEYS, ...WARP_KEYS, ...LFO_KEYS] as const;
/** キーのない行。 */
export const PARTS = [...LANES, ...WARP, ...WAVES, ...LFOS] as const;
