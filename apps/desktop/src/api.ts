import { invoke } from "@tauri-apps/api/core";
import type { Command, Project } from "./types";

export const getProject = () => invoke<Project>("get_project");

/** 状態を変える唯一の入口。成功すると変更後のプロジェクトが返る。 */
export const dispatch = (command: Command) => invoke<Project>("dispatch", { command });
