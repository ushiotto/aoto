// 自分の欄を持つものの行を 1 つに: エンベロープ、ワープと波形、切れ目、LFO、音を探す欄、ドラムのパッド。
import { LANES } from "./keylessLane";
import { BROWSER, BROWSER_KEYS } from "./keymapBrowser";
import { LANE_KEYS } from "./keymapLane";
import { LFO_KEYS, LFOS } from "./keymapLfo";
import { PAD_KEYS, PADS } from "./keymapPads";
import { SLICE_KEYS, SLICES } from "./keymapSlice";
import { TABLE_KEYS, TABLES } from "./keymapTable";
import { WARP, WARP_KEYS } from "./keymapWarp";
import { WAVES } from "./keymapWave";

export { KEY_CHANGES } from "./keylessKeys";
export { PLACE_KEYS } from "./keymapPlace";
export { SCENE_KEYS, SCENES } from "./keymapScenes";
export { SONG_KEYS, SONGS } from "./keymapSong";
export { TRACK_KEYS } from "./keymapTracks";

/** キーのある行。 */
export const PART_KEYS = [
  ...LANE_KEYS,
  ...WARP_KEYS,
  ...SLICE_KEYS,
  ...TABLE_KEYS,
  ...LFO_KEYS,
  ...BROWSER_KEYS,
  ...PAD_KEYS,
] as const;
/** キーのない行。 */
export const PARTS = [...LANES, ...WARP, ...SLICES, ...TABLES, ...WAVES, ...LFOS, ...BROWSER, ...PADS] as const;
