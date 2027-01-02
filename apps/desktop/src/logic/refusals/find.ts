// 断られた理由が指しているものを、いま画面にあるプロジェクトから探す。
import type { DeviceId, MacroId, PadId, PlacementRef, Project, RackChainId, RackId, Ref, TrackId } from "../../types";
import { nameOf } from "../devices";
import { hostsOf, type ChainHost } from "../host";
import { macroViews } from "../macros";
import { padLabel } from "../padGrid";
import { knownPads } from "../pads";
import { plain } from "../plainText";
import { laneRow, linesOf, rackName, racksOf } from "../racks";

/** 指しているもの 1 つ。`known` は、いま画面にあるときの名前。 */
export interface Named {
  noun: string;
  ref: Ref<number> | { clip: number };
  known: string | undefined;
}

export const quoted = (name: string): string => `「${plain(name)}」`;

const byId = (noun: string, id: number, name: string | undefined): Named => ({
  noun,
  ref: { id },
  known: name === undefined ? undefined : quoted(name),
});

const first = <T>(hosts: readonly ChainHost[], find: (host: ChainHost) => T | undefined): T | undefined => {
  for (const host of hosts) {
    const found = find(host);
    if (found !== undefined) return found;
  }
  return undefined;
};

function macroLabel(host: ChainHost, id: MacroId): string | undefined {
  return racksOf(host)
    .flatMap((rack, at) => macroViews(host, at + 1, rack))
    .find(({ macro }) => macro.id === id)?.label;
}

/** `project` にあるものを、ID (トラックは番号でも) で探す口。名前は、画面の読み上げと同じ。 */
export function finderIn(project: Project) {
  const hosts = hostsOf(project);
  const { tracks } = project;

  const trackNamed = (ref: Ref<TrackId>): Named => {
    const own = typeof ref === "number" ? tracks[ref - 1] : tracks.find(({ id }) => id === ref.id);
    return { noun: "トラック", ref, known: own && quoted(own.name) };
  };
  const deviceNamed = (id: DeviceId): Named =>
    byId(
      "デバイス",
      id,
      first(hosts, (host) => {
        const own = host.devices.find((device) => device.id === id);
        return own && nameOf(host, own);
      }),
    );
  const rackNamed = (id: RackId): Named =>
    byId(
      "ラック",
      id,
      first(hosts, (host) => (racksOf(host).some((rack) => rack.id === id) ? rackName(host, id) : undefined)),
    );
  const chainNamed = (id: RackChainId): Named =>
    byId(
      "チェーン",
      id,
      first(hosts, (host) => (linesOf(host).length === 0 ? undefined : laneRow(host, id)?.label)),
    );
  const macroNamed = (id: MacroId): Named =>
    byId(
      "マクロ",
      id,
      first(hosts, (host) => macroLabel(host, id)),
    );
  const padNamed = (id: PadId): Named => {
    const own = tracks.flatMap((track) => knownPads(track)).find((pad) => pad.id === id);
    return byId("パッド", id, own && padLabel(project, own));
  };
  /** 曲の配置。名前は、中のクリップのもの。 */
  const placementNamed = (ref: PlacementRef): Named => {
    const all = tracks.flatMap(({ song }) => song?.list ?? []);
    const own = typeof ref === "number" ? undefined : all.find(({ clip }) => clip.id === ref.clip);
    return { noun: "配置", ref, known: own && quoted(own.clip.name) };
  };
  return { placementNamed, trackNamed, deviceNamed, rackNamed, chainNamed, macroNamed, padNamed };
}
