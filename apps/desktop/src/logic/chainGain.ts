// ラックのチェーンの音量を、つまみの値として読み書きする (src/logic/knobs.ts の一部)。センドの量と同じ目盛りで動く。
import type { Project, Rack, RackChain } from "../types";
import { hostsOf } from "./host";
import type { Knobs } from "./knobs";
import { chainKey, type Owner } from "./owner";
import { setChainGain } from "./rackEdit";
import { racksOf } from "./racks";

/** 量が 1 つだけのもの (センドとチェーン) のつまみ。 */
export const levelKnobs = (level: number, set: (value: number) => ReturnType<Knobs["set"]>): Knobs => ({
  read: (param) => (param === "level_db" ? level : undefined),
  set: (_param, value) => set(value),
});

export function chainKnobs(project: Project, owner: Owner): Knobs | null {
  for (const host of hostsOf(project))
    for (const rack of racksOf(host)) {
      const chain = rack.chains.find(({ id }) => chainKey(id) === owner);
      if (chain !== undefined) return levelKnobs(chain.gain_db, (value) => setChainGain(host, rack, chain, value));
    }
  return null;
}

/** `racks` のチェーンを、`gainOf` の答える音量にしたもの。どれも変わらなければ null。 */
export function withGains(racks: readonly Rack[] = [], gainOf: (chain: RackChain) => number): Rack[] | null {
  if (racks.every(({ chains }) => chains.every((chain) => gainOf(chain) === chain.gain_db))) return null;
  return racks.map((rack) => ({
    ...rack,
    chains: rack.chains.map((chain) => ({ ...chain, gain_db: gainOf(chain) })),
  }));
}
