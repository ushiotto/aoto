// 撮影と機能地図での、キーの割り当て。中身は、キーの登録簿から作った既定 (Rust の register.json と同じ: src/logic/keyRegister.test.ts)。
import { keyReport, keysAfter } from "../src/test/keyModel";
import type { Outcome } from "../src/logic/refusal";
import type { Request, View } from "../src/types";

type KeyRequest = Extract<Request, { op: "keys" | "keys_set" | "keys_reset" }>;
export const isKeys = (request: Request): request is KeyRequest =>
  request.op === "keys" || request.op === "keys_set" || request.op === "keys_reset";

let report = keyReport();

export function answerKeys(request: KeyRequest, view: View): Outcome {
  const answer = request.op === "keys" ? report : keysAfter(report, request);
  if ("kind" in answer) return { ok: false, refusal: answer };
  report = answer;
  return { ok: true, view: { ...view, keys: report } };
}
