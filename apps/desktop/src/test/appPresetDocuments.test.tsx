// プリセットを当てたデバイスの行き先は、文書ごとのもの。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { external, NEXT_DOC } from "./appHarness";
import { app } from "./appRole";
import { CHAIN, settled } from "./chainHarness";
import { eqDevice } from "./deviceFixtures";
import { project, track } from "./fixtures";
import { present } from "./present";
import { click, loads, openChainPresets, openFilterPresets, openLibrary, SONG } from "./presetScene";

vi.mock(import("../api"));

/** Bass のチェーンの 4 番めを、`id` のデバイスにした曲。 */
const songAt = (...ids: number[]) =>
  project({
    tracks: [track({ devices: [...CHAIN.slice(0, 3), ...ids.map((id) => eqDevice({ id }))] }), ...SONG.tracks.slice(1)],
  });

test("where a device went in one document says nothing about the devices of the next one", async () => {
  await openLibrary();
  await openFilterPresets();
  await click("Warm を当てる");
  const heir = present(app.current.project.tracks[0]?.devices[3]).id;
  expect(heir).not.toBe(1004);
  await click("プリセットの欄を閉じる");
  // 次の文書には、同じ番号のデバイスが 2 つとも、別々にある。
  external({ project: songAt(1004, heir), document: NEXT_DOC, revision: 0 }, { op: "new" });
  await settled();
  await openChainPresets();
  await click("プリセットの欄を閉じる");
  await click("Bass 4 EQ");
  await click("Bass 4 EQ のプリセット");
  external({ project: songAt(heir), revision: 1 }, { op: "show" });
  await settled();
  expect(screen.queryByRole("region", { name: "プリセット" })).toBeNull();
  expect(loads()).toHaveLength(1);
});
