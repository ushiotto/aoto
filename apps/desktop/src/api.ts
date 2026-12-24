import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import type { Command, Project } from "./types";

/** 画面が描くのに必要なものすべて。 */
export interface View {
  project: Project;
  /** 開いているファイル。まだ保存していなければ null。 */
  path: string | null;
  /** 保存していない変更があるか。 */
  dirty: boolean;
}

/** 新規・開く・保存。CLI (`aoto --live new / open / save`) が送るものと同じ形。 */
export type FileRequest = { op: "new" } | { op: "open"; path: string } | { op: "save"; path: string | null };

/** 画面の外 (CLI) から来た操作。 */
export type ExternalRequest = FileRequest | { op: "dispatch"; command: Command };

/** CLI など、画面の外から来た変更を受け取る。戻り値は購読解除の関数。 */
export function onExternalChange(handler: (change: { view: View; request: ExternalRequest }) => void) {
  const unlisten = listen<{ view: View; request: ExternalRequest }>("external_change", (e) => {
    handler(e.payload);
  });
  const stop = async () => {
    (await unlisten)();
  };
  return () => {
    void stop();
  };
}

export const getView = () => invoke<View>("get_view");

/** プロジェクトの中身を変える唯一の入口。 */
export const dispatch = (command: Command) => invoke<View>("dispatch", { command });

export const file = (request: FileRequest) => invoke<View>("file", { request });

const FILTERS = [{ name: "aoto プロジェクト", extensions: ["aoto"] }];

/** 開くファイルを選んでもらう。やめたら null。 */
export const pickFileToOpen = () => open({ multiple: false, directory: false, filters: FILTERS });

/** 保存先を選んでもらう。やめたら null。 */
export const pickFileToSave = (current: string | null) =>
  save({ defaultPath: current ?? "untitled.aoto", filters: FILTERS });

/** 保存していない変更を捨ててよいか確かめる。 */
export const confirmDiscard = () =>
  ask("保存していない変更があります。捨てて続けますか?", { title: "aoto", kind: "warning" });
