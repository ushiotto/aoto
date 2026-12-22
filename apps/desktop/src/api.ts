import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Command, Project } from "./types";

/** CLI など、画面の外から来た変更を受け取る。戻り値は購読解除の関数。 */
export function onExternalChange(handler: (change: { project: Project; command: Command }) => void) {
  const unlisten = listen<{ project: Project; command: Command }>("external_change", (e) => handler(e.payload));
  return () => void unlisten.then((stop) => stop());
}

export const getProject = () => invoke<Project>("get_project");

/** 状態を変える唯一の入口。成功すると変更後のプロジェクトが返る。 */
export const dispatch = (command: Command) => invoke<Project>("dispatch", { command });
