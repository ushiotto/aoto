import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import type { Command, ExternalChange, Request, View } from "./types";

/** 新規・開く・保存。CLI (`aoto --live new / open / save`) が送るものと同じ形。 */
export type FileRequest = Exclude<Request, { op: "show" | "dispatch" | "batch" }>;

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

/** アプリに依頼する唯一の入口。CLI (`aoto --live ...`) が送るものと同じ形で、アプリの中の同じ実行口に届く。 */
const execute = (request: Request) => invoke<View>("execute", { request });

export const getView = () => execute({ op: "show" });

/**
 * プロジェクトの中身を変える唯一の入口。`gesture` は、つまみを続けて動かしたときの合言葉 (src/logic/gesture.ts)。
 */
export const dispatch = (command: Command, gesture?: string) =>
  execute(gesture === undefined ? { op: "dispatch", command } : { op: "dispatch", command, gesture });

export const file = (request: FileRequest) => execute(request);

const FILTERS = [{ name: "aoto プロジェクト", extensions: ["aoto"] }];

/** 開くファイルを選んでもらう。やめたら null。 */
export const pickFileToOpen = () => open({ multiple: false, directory: false, filters: FILTERS });

/** 保存先を選んでもらう。やめたら null。 */
export const pickFileToSave = (current: string | null) =>
  save({ defaultPath: current ?? "untitled.aoto", filters: FILTERS });

/** 保存していない変更を捨ててよいか確かめる。 */
export const confirmDiscard = () =>
  ask("保存していない変更があります。捨てて続けますか?", { title: "aoto", kind: "warning" });
