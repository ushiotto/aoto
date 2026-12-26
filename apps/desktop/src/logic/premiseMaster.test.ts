// マスターのデバイスについての依頼が当てにするもの。
import { expect, test } from "vitest";
import { limiterDevice } from "../test/deviceFixtures";
import { project, track, view } from "../test/fixtures";
import type { Project } from "../types";
import type { ScreenCommand } from "./action";
import { checkedRequest } from "./premise";

const sent = (seen: Project, now: Project, command: ScreenCommand) =>
  checkedRequest([command], view({ project: seen }), view({ project: now, revision: 7 })) !== null;

test("a request about a device on the master goes only while that device is there", () => {
  const limited = project({ master: { volume_db: 0, devices: [limiterDevice()] } });
  const on = { track: "master", device: { id: 1009 } } as const;
  const about: ScreenCommand[] = [
    { type: "device_remove", ...on },
    { type: "device_move", ...on, position: 1 },
    { type: "device_set_bypass", ...on, bypassed: true },
    { type: "device_set_key", ...on, source: null },
    { type: "device_set_param", ...on, param: "lim_ceiling_db", value: -1 },
  ];
  for (const command of about) {
    expect(sent(limited, limited, command), command.type).toBe(true);
    expect(sent(limited, project(), command), command.type).toBe(false);
    // トラックに同じ番号のデバイスがあっても、マスターのものではない。
    expect(sent(limited, project({ tracks: [track({ devices: [limiterDevice()] })] }), command), command.type).toBe(
      false,
    );
  }
  // マスターは消えないので、足すのはいつでもできる。
  expect(sent(limited, project(), { type: "device_insert", track: "master", position: 1, kind: "limiter" })).toBe(true);
});
