import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { asRefusal, type Outcome } from "./logic/refusal";
import type { ExternalChange, Request, View } from "./types";

/** CLI など、画面の外から来た変更を受け取る。戻り値は購読解除の関数。 */
export function onExternalChange(handler: (change: ExternalChange) => void) {
  const unlisten = listen<ExternalChange>("external_change", (e) => {
    handler(e.payload);
  });
  const stop = async () => {
    (await unlisten)();
  };
  return () => {
    void stop();
  };
}

/**
 * アプリに依頼する唯一の入口。CLI (`aoto --live ...`) が送るものと同じ形で、アプリの中の同じ実行口に届く。
 * 依頼の組み立て (前提の文書と revision を添える) は src/logic/request.ts。
 *
 * 断られても reject しない: 結果は、通ったあとの表示か、種類つきの断り ({@link Outcome}) のどちらか。
 * 呼ぶ側は、断りの種類で反応を選ぶ (src/logic/refusal.ts)。
 */
export const execute = (request: Request): Promise<Outcome> =>
  invoke<View>("execute", { request }).then(
    (view): Outcome => ({ ok: true, view }),
    (error: unknown): Outcome => ({ ok: false, refusal: asRefusal(error) }),
  );

const FILTERS = [{ name: "aoto プロジェクト", extensions: ["aoto"] }];

/** 開くファイルを選んでもらう。やめたら null。 */
export const pickFileToOpen = () => open({ multiple: false, directory: false, filters: FILTERS });

/** 保存先を選んでもらう。やめたら null。 */
export const pickFileToSave = (current: string | null) =>
  save({ defaultPath: current ?? "untitled.aoto", filters: FILTERS });

/** 保存していない変更を捨ててよいか確かめる。 */
export const confirmDiscard = () =>
  ask("保存していない変更があります。捨てて続けますか?", { title: "aoto", kind: "warning" });
