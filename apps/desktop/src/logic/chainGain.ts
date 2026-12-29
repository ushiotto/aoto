// ラックのチェーンの音量と、センドの量を、つまみの値として読み書きする (src/logic/knobs.ts の一部)。どちらも同じ目盛りで動く。
import type { Project, Rack, RackChain } from "../types";
import { hostsOf } from "./host";
import type { Knobs } from "./knobs";
import { chainKey, sendKey, type Owner } from "./owner";
import { setChainGain } from "./rackEdit";
import { racksOf } from "./racks";
import { setSend } from "./routing";

/** 量が 1 つだけのもの (センドとチェーン) のつまみ。 */
const levelKnobs = (level: number, set: (value: number) => ReturnType<Knobs["set"]>): Knobs => ({
  read: (param) => (param === "level_db" ? level : undefined),
  set: (_param, value) => set(value),
});

export function sendKnobs(project: Project, owner: Owner): Knobs | null {
  for (const track of project.tracks) {
    const send = track.sends.find(({ to }) => sendKey(track.id, to) === owner);
    if (send !== undefined) return levelKnobs(send.level_db, (value) => setSend(track.id, send.to, value));
  }
  return null;
}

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
