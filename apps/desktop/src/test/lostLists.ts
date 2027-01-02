// 並びが届かなかった画面: 変わった知らせはなくなり、次の知らせには番号だけが付く。読み直しの答えは、届けるまで来ない。
import { act } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "../api";
import type { Project } from "../types";
import { external } from "./appHarness";
import { advance, forWindow } from "./appRole";
import { settled } from "./chainHarness";

/** 外で `project` になったが、その知らせは届かなかった。戻り値を呼ぶと、読み直した答えが届く。 */
export async function loseLists(project: Project) {
  const execute = vi.mocked(api.execute).getMockImplementation();
  let open: (() => void) | undefined;
  const gate = new Promise<void>((resolve) => {
    open = resolve;
  });
  vi.mocked(api.execute).mockImplementation(async (request) => {
    if (request.op === "show") await gate;
    const outcome = await execute?.(request);
    if (!outcome) throw new Error("no app");
    return outcome;
  });
  forWindow(advance({ revision: 1, project }));
  act(() => {
    external({}, { op: "audio_restart" });
  });
  await settled();
  return async () => {
    open?.();
    await settled();
  };
}
