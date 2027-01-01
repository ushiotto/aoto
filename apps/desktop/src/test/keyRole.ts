// キーの割り当てを持つアプリ役。
import type { Refusal, Request, View } from "../types";
import { app } from "./appRole";
import { keyReport, keysAfter } from "./keyModel";

/** キーを替える依頼に答える ({@link import("./appHarness").answering} に渡す)。 */
export function keysAnswer(request: Request): Partial<View> | Refusal {
  if (request.op !== "keys_set" && request.op !== "keys_reset") return {};
  const answer = keysAfter(app.keys ?? keyReport(), request);
  if ("kind" in answer) return answer;
  app.keys = answer;
  return { keys: answer };
}
