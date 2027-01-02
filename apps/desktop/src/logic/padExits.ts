// ドラムのパッドの出口: どのチェーンを名指しできて、いま効いているか、チェーンにどのパッドが入るか。DOM に依存しない。
//
// 決まりは aoto-core の exits.rs と同じ (答え合わせ: src/test/padChains.test.ts)。効くのは、音源のすぐうしろのラックだけで、見るのは位置だけ (バイパスでは変わらない。ラックまるごとのバイパスでは、名指しは残り、音だけが素通しになる)。ほかの音源の
// うしろに隠れているパッドは何も名指ししないので、そのあいだは、画面も出口の話をしない。
import type { Pad, Rack, RackChainId, Track } from "../types";
import type { ScreenCommand } from "./action";
import type { ChainHost } from "./host";
import { isDrums, knownPads } from "./pads";
import { membersOf, racksOf } from "./racks";

type Kit = Pick<ChainHost, "devices" | "racks" | "pads">;

/** 音源のすぐうしろに始まるラック。なければ null。 */
export function rackBehind({ devices, racks = [] }: Kit): Rack | null {
  const source = devices.findIndex(({ kind }) => kind === "instrument");
  const first = source === -1 ? undefined : devices[source + 1]?.id;
  return racks.find((rack) => first !== undefined && membersOf(rack)[0] === first) ?? null;
}

/** パッドの出口 1 つ。 */
export interface Exit {
  chain: RackChainId;
  /** チェーンの番号 (1 始まり)。 */
  number: number;
  /** 番号と名前。休んでいるラックのものなら、ラックの番号も。 */
  name: string;
  /** 名指しが、いまは効いていないか。 */
  resting: boolean;
}

const exitsOf = (host: ChainHost): Exit[] => {
  const behind = rackBehind(host);
  return racksOf(host).flatMap((rack, at) =>
    rack.chains.map(({ id, name }, index) => {
      const own = name === "" ? String(index + 1) : `${index + 1} ${name}`;
      const resting = rack !== behind;
      return { chain: id, number: index + 1, name: resting ? `ラック ${at + 1} の ${own}` : own, resting };
    }),
  );
};

/** `pad` が名指ししている出口。名指しがないか、パッドが隠れていれば null。 */
export function exitOf(host: ChainHost, pad: Pad): Exit | null {
  if (!isDrums(host)) return null;
  return exitsOf(host).find(({ chain }) => chain === pad.chain) ?? null;
}

/** パッドの出口を選ぶ欄。 */
export interface ExitPick {
  chosen: Exit | null;
  /** 選べるもの。休んでいる名指しは、いま選ばれているときだけ入る (選び直すことはできない)。 */
  choices: readonly Exit[];
  /** 選ぶと何が起きるか、いま何が起きているか。 */
  told: string;
}

/** `pad` の出口の欄。選べるチェーンも、いまの名指しもなければ null。 */
export function exitPick(host: ChainHost, pad: Pad): ExitPick | null {
  if (!isDrums(host)) return null;
  const chosen = exitOf(host, pad);
  const choices = exitsOf(host).filter((exit) => !exit.resting || exit.chain === chosen?.chain);
  if (choices.length === 0) return null;
  return { chosen, choices, told: toldOf(chosen, rackBehind(host)?.bypassed === true) };
}

function toldOf(chosen: Exit | null, passing: boolean): string {
  if (chosen?.resting === true) return "休み: ラックが音源のすぐうしろにないので、名指しなしと同じに鳴る";
  if (passing) return "ラックがバイパス中なので、どのチェーンも通らずに出る";
  return chosen === null ? "1 本めと、名指しされていないチェーンに出る" : "このチェーンだけに出る";
}

/** チェーンに、どのパッドが入るか。パッドの話をしなくてよいチェーンなら null。 */
export function chainHears(host: ChainHost, rack: Rack, chain: RackChainId): string | null {
  // まだ分からなければ、何枚とも言わない。
  const pads = knownPads(host);
  if (!isDrums(host) || pads.length === 0) return null;
  const named = pads.filter((pad) => pad.chain === chain).length;
  if (rackBehind(host) !== rack) return named === 0 ? null : `休み: ${named} 枚の名指しは効かず、すべてのパッドが入る`;
  if (rack.bypassed === true)
    return named === 0 ? null : `ラックがバイパス中: ${named} 枚の名指しは休み、どのパッドも素通しで出る`;
  if (rack.chains.length === 1 && named === 0) return null;
  const isFirst = rack.chains[0]?.id === chain;
  if (named === 0) return "名指しのないパッドが入る";
  return isFirst ? `名指しのないパッドと、名指しした ${named} 枚が入る` : `名指しした ${named} 枚だけが入る`;
}

/** パッドの出口を `chain` にする (null なら、名指しをやめる)。 */
export const setPadChain = (
  track: Pick<Track, "id">,
  pad: Pick<Pad, "id">,
  chain: RackChainId | null,
): ScreenCommand => ({
  type: "pad_set_chain",
  track: { id: track.id },
  pad: { id: pad.id },
  chain: chain === null ? null : { id: chain },
});
