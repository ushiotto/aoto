// つまみに付ける「このマクロが回している」の印。DOM に依存しない。
import type { Project } from "../types";
import { hostsOf, pointAt, type ChainHost } from "./host";
import { macroViews } from "./macros";
import { targetText } from "./mapWords";
import { racksOf } from "./racks";

const marksIn = (host: ChainHost): (readonly [string, string])[] =>
  racksOf(host).flatMap((rack, index) =>
    macroViews(host, index + 1, rack).flatMap(({ macro, caption }) =>
      macro.targets.map(
        ({ device, param }) =>
          [
            targetText({ type: "device_param", track: pointAt(host.id), device: { id: device }, param }),
            caption,
          ] as const,
      ),
    ),
  );

/** 部品の名前 (`data-map`) ごとの、それを回すマクロの名前。つまみは、どの欄にあっても、これを見て印を付ける。 */
export const turnedBy = (project: Project): ReadonlyMap<string, string> =>
  new Map(hostsOf(project).flatMap((host) => marksIn(host)));
