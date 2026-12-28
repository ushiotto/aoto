// 途中のもの (src/test/unfinishedCases.ts) のうち、ラックの、選んで開いたチェーン。消えて戻れば、選んでいないのと同じ。
import { fireEvent, screen } from "@testing-library/react";
import { CHAIN, settled } from "./chainHarness";
import { project, track } from "./fixtures";
import { chainOfRack, rackOf } from "./rackFixtures";
import type { Unfinished } from "./unfinishedCases";

const [, drive, crush] = CHAIN.map(({ id }) => id);
const rack = rackOf(70, chainOfRack(71, [drive ?? 0]), chainOfRack(72, [crush ?? 0]));
const song = (racked: boolean) =>
  project({
    tracks: [track({ devices: [...CHAIN], ...(racked && { racks: [rack] }) }), track({ id: 11, name: "Drums" })],
  });

export const RACK_CASES: Unfinished[] = [
  {
    what: "the chain of a rack that was opened",
    owner: "hooks/useRackFold.ts",
    begin: async () => {
      fireEvent.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
      await settled();
      fireEvent.click(screen.getByRole("button", { name: /^Bass ラック 1 チェーン 2/u }));
      return () => {
        for (const row of screen.queryAllByRole("button", { name: /^Bass ラック/u })) fireEvent.click(row);
      };
    },
    trace: '[data-rack-chain="72"][aria-expanded=true]',
    from: song(true),
    gone: song(false),
  },
];
