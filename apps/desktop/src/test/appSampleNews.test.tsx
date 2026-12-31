// 音の読み込みの知らせは、表示の全体を運ばない。前や後ろのプロジェクトの横に、新しい音の状態を並べない。
import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import * as api from "../api";
import { DOC, external, holdNextAnswer, requests } from "./appHarness";
import { settled } from "./chainHarness";
import { tellSamples } from "./sampleNews";
import { face, loaded, openSampler, song } from "./samplerHarness";

vi.mock(import("../api"));

const reading = () => face().queryByText(/読み込んでいます/u) !== null;

test("news that comes before the answer to the edit waits for that answer", async () => {
  const user = await openSampler();
  expect(reading()).toBe(false);
  const deliver = holdNextAnswer();
  await user.keyboard("{Meta>}z{/Meta}");
  await settled();
  expect(requests()).toHaveLength(1);
  // アプリでは、編集のあとで、音が 1 つ読めなくなっている。画面は、まだ編集の前のプロジェクトを出している。
  tellSamples([loaded(40, "loading")]);
  expect(reading()).toBe(false);
  deliver();
  await settled();
  expect(reading()).toBe(true);
});

test("news that comes late does not put back what a newer view has shown", async () => {
  await openSampler({ samples: [loaded(40, "loading")] });
  const tell = vi.mocked(api.onSamplesChanged).mock.lastCall?.[0];
  external({ revision: 1, project: song(40, { smp_start: 0.2 }), samples: [loaded(40)] }, { op: "show" });
  await settled();
  expect(reading()).toBe(false);
  tell?.({ document: DOC, since: "0", sequence: "1", samples: [loaded(40, "loading")], files: [] });
  await settled();
  expect(reading()).toBe(false);
});

test("a file found missing while it was read is shown without another request", async () => {
  const user = await openSampler({ samples: [loaded(40, "loading")] });
  const file = "aa.wav";
  tellSamples([loaded(40, "missing")], [{ asset: 40, file, state: "missing", checked: "length" }]);
  await user.click(face().getByRole("button", { name: "足りないファイル…" }));
  expect(screen.getByRole("alertdialog", { name: "音声ファイル" }).textContent).toContain("見つからない");
  expect(requests()).toEqual([]);
});
