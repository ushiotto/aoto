// 画面 (GUI) にまだ操作がなく、CLI からしか実行できない Command の一覧。
// ここに無い variant は必ず画面のどこかから dispatch されていなければならない (src/test/parity.test.ts が検査する)。
// 画面に操作を足したら、その行をここから消す。
import type { Command, Request } from "./types";

export const cliOnly: Partial<Record<Command["type"], string>> = {};

/**
 * 画面にまだ操作がなく、CLI からしか送れない依頼 (Request の op: 新規・開く・保存など、Command ではない操作)。
 * 決まりは上と同じ: ここに無い op は、画面のどこかから送られていなければならない。
 */
export const cliOnlyRequests: Partial<Record<Request["op"], string>> = {
  batch:
    "画面の操作は、どれも Command 1 つで足りている (ドラッグは離したときに 1 つ送り、つまみの連打は gesture でまとまる)。スクリプトから編集をまとめて送るためのもの",
};
