// コマンドが断られる理由の見本 (Rust が書き出したもの。どの理由も、1 つはある) と、それを読むときに画面にあるもの。
import { namesIn } from "../logic/refusals/names";
import type { Project } from "../types";
import { project, track } from "./fixtures";

export { REFUSALS } from "../bindings/REFUSALS";

/** 見本の指すものが、1 つもない。 */
export const NOTHING: Project = { ...project({ tracks: [] }), scenes: [] };
const FILTER = 104;
/** トラック「Bass」(ID 1) と、そのフィルター (104) の入ったラック (7。チェーン 8 とマクロ 9)、リターン「Room」(ID 2)。 */
export const SOMETHING: Project = project({
  tracks: [
    track({
      id: 1,
      name: "Bass",
      racks: [
        {
          id: 7,
          chains: [{ id: 8, name: "Dry", gain_db: 0, muted: false, devices: [FILTER] }],
          macros: [{ id: 9, name: "Bite", value: 0, targets: [] }],
        },
      ],
    }),
    track({ id: 2, name: "Room", role: "return", clips: [] }),
  ],
});
/** {@link SOMETHING} の呼び方。 */
export const NAMES = namesIn(SOMETHING);
export const CUTOFF = { type: "device_param", device: FILTER, param: "cutoff_hz" } as const;
