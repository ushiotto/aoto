// 音声ファイルを使っているトラックの、答え合わせ。答え (src/test/rules/) は、本物の Command を実行したもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, test } from "vitest";
import { usersOf } from "../logic/assetUse";
import { ASSET_USES, PROJECT as USED } from "./rules/assetUses";

test("a sound is in use exactly where the app says it is", () => {
  const users = ASSET_USES.map(({ asset }) => usersOf(USED, asset).map(({ id }) => id));
  expect(users).toEqual(ASSET_USES.map(({ user }) => [user].filter((id) => id !== null)));
});
