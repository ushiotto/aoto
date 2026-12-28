import type { Action } from "../logic/action";
import { arrived, EFFECT_KINDS, KIND_NAMES } from "../logic/devices";
import { findHost, type ChainHost } from "../logic/host";
import { insertInto } from "../logic/rackMoves";
import type { DeviceId, RackChain } from "../types";

interface Props {
  host: ChainHost;
  chain: RackChain;
  /** 読み上げの名前の頭 (どのラックの、どのチェーンか)。 */
  label: string;
  run: (action: Action) => void;
  onAdded: (device: DeviceId) => void;
  /** このチェーンに足す、プリセットの欄を開く。 */
  onPresets: () => void;
}

/** 一覧のうち、エフェクトの種類ではないもの。 */
const PRESETS = "presets";

/** ラックのチェーンのうしろに、エフェクトを足す欄。種類を選ぶか、いちばん下の「プリセット…」から、プリセットの欄を開く。 */
export function EffectAdd({ host, chain, label, run, onAdded, onPresets }: Props) {
  return (
    <select
      className="effect-add"
      aria-label={`${label} にエフェクトを足す`}
      title="このチェーンのうしろに、エフェクトを足す"
      value=""
      onChange={(e) => {
        if (e.target.value === PRESETS) {
          onPresets();
          return;
        }
        const kind = EFFECT_KINDS.find((candidate) => candidate === e.target.value);
        if (kind === undefined) return;
        const before = host.devices.map(({ id }) => id);
        run({
          alone: insertInto(host, chain.id, kind),
          passed: ({ project }) => {
            const added = arrived(before, findHost(project, host.id)?.devices ?? []);
            if (added !== undefined) onAdded(added.id);
          },
        });
      }}
    >
      <option value="">＋</option>
      {EFFECT_KINDS.map((kind) => (
        <option key={kind} value={kind}>
          {KIND_NAMES[kind]}
        </option>
      ))}
      <option value={PRESETS}>プリセット…</option>
    </select>
  );
}
