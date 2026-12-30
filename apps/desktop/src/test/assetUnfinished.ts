// 途中のもの (src/test/unfinishedCases.ts) のうち、音声ファイルの片づけのもの。問いは、名指ししたファイルを調べた答えに付いている。
import { fireEvent, screen } from "@testing-library/react";
import type { AssetReport } from "../types";
import { answering } from "./appHarness";
import { chainApp } from "./chainHarness";
import { project, track } from "./fixtures";
import { asset, samplerDevice } from "./samplerFixture";
import { press } from "./screenSteps";
import type { Unfinished } from "./unfinishedCases";

const REPORT: AssetReport = {
  unused: [{ file: "a.wav", bytes: 1024 }],
  restored: [],
  removed: [],
  left: [],
  quarantine: [
    { folder: "quarantine-old", at: "2020-01-01T00:00:00Z", why: "unused", files: [{ file: "b.wav", bytes: 1024 }] },
  ],
};
const DEVICES = [samplerDevice(40)];
const FROM = project({ tracks: [track({ devices: DEVICES })], assets: [asset(40, "kick.wav")] });

export const ASSET_CASES: Unfinished[] = [
  {
    what: "the question before files are deleted for good",
    owner: "components/TidyAssets.tsx",
    begin: async () => {
      answering((request, current) =>
        request.op === "asset_unused" ? { asset_report: REPORT } : chainApp(request, current),
      );
      await press("Bass のデバイスチェーン");
      await press("音を選ぶ…");
      await press("一覧…");
      await press("使われていないファイルを調べる");
      await press("隔離する");
      return () => {
        const yes = screen.queryByRole("button", { name: "隔離して、消す" });
        if (yes !== null) fireEvent.click(yes);
      };
    },
    trace: '[aria-label="隔離してよいか"]',
    from: FROM,
    gone: project({ tracks: [track({ devices: DEVICES, name: "Sub" })], assets: [asset(40, "kick.wav")] }),
  },
];
