// プリセットに入る、ドラムのパッドについての言葉。React にも Tauri にも依存しない。
import type { ChainHost } from "./host";
import { isDrums, padsOf } from "./pads";
import type { PresetAim } from "./presetTrail";

/**
 * `aim` を保存すると一緒に入るパッドのこと。入らなければ null。パッドの名前は、取り込んだファイルの名前のことがあるので、保存する前に言う。
 * 隠れているパッド (ほかの音源を選んでいる) は入らない (突き合わせ: crates/aoto-app/tests/preset_kits.rs)。
 */
export function padsKept(host: ChainHost, { device, rack, into }: PresetAim): string | null {
  const { devices } = host;
  const pads = padsOf(host);
  const own = devices.find(({ id }) => id === device);
  const whole = device === null && rack === undefined && into === undefined;
  if (pads?.length === 0 || !isDrums(host) || !(whole || own?.kind === "instrument")) return null;
  // まだ読んでいなくても、1 枚はある。
  return `パッド${pads === null ? "" : ` ${pads.length} 枚`}と、その音も入ります。パッドの名前 (ファイルの名前のことも) が、そのまま残ります`;
}
