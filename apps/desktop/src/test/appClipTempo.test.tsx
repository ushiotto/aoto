// オーディオクリップの音から聞こえたテンポ: 言うだけで、押すと 1 つの編集になる。
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { settled } from "./chainHarness";
import { audioClip } from "./clipFixtures";
import { requests } from "./appHarness";
import { changed, face, openClip, PAD, sentAll, song, states } from "./clipHarness";
import { button, REFS } from "./warpHarness";

vi.mock(import("../api"));

const asked = () => vi.mocked(api.read).mock.calls.filter(([{ op }]) => op === "clip_tempo").length;

test("the tempo that is heard is said, and one press uses it as one edit", async () => {
  const user = await openClip({ samples: states() });
  await settled();
  expect(face().getByText("聞こえたテンポ 150 BPM、1 拍め 0.1 秒").title).toContain("名前では 75 BPM");
  expect(sentAll()).toEqual([]);
  await user.click(button("名前の 75 BPM を使う"));
  await settled();
  const batches = requests().filter(({ op }) => op === "batch");
  expect(batches).toHaveLength(1);
  expect(batches[0]).toMatchObject({
    commands: [
      { type: "clip_set_warp_tempo", ...REFS, bpm: 75 },
      { type: "clip_set_start", ...REFS, frame: 4800 },
      { type: "clip_set_length", ...REFS, beats: 2 },
    ],
  });
});

test("a sound that is not loaded is not asked about, and one with no tempo says why", async () => {
  await openClip({ samples: states("loading") });
  await settled();
  expect(asked()).toBe(0);
  expect(face().queryByText(/聞こえたテンポ/u)).toBeNull();
  changed(1, { project: song({}, audioClip({ id: 51, asset: PAD.id })), samples: states() });
  await settled();
  expect(asked()).toBe(1);
  expect(face().getByText("テンポは分からない: 短すぎて、比べられない")).toBeDefined();
  expect(face().queryByRole("button", { name: /を使う/u })).toBeNull();
});

test("the tempo of the clip before is not said of the clip as it is now", async () => {
  await openClip({ samples: states() });
  await settled();
  expect(face().queryByText(/聞こえたテンポ/u)).not.toBeNull();
  // 次の答えは、届かない。
  const late = vi.fn<typeof api.read>().mockReturnValue(new Promise(() => {}));
  vi.mocked(api.read).mockImplementation(late);
  changed(1, { project: song({}, audioClip({ id: 51, asset: PAD.id })), samples: states() });
  await settled();
  expect(late).toHaveBeenCalled();
  expect(face().queryByText(/聞こえたテンポ/u)).toBeNull();
  expect(face().queryByRole("button", { name: /を使う/u })).toBeNull();
});
