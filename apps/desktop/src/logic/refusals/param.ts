import type { ParamError } from "../../types";
import { KIND_NAMES } from "../devices";
import { allowedText, foundText, labelOf, refusedValue, unitOf } from "./values";

/** デバイスの値が断られた理由。 */
export function paramText(why: ParamError): string {
  const { param } = why.of;
  switch (why.name) {
    case "out_of_range":
      return `${labelOf(param)}は ${allowedText(param)}です。${refusedValue(foundText(why.of.found, unitOf(param)))}`;
    case "not_a_number":
      return `${labelOf(param)}は ${allowedText(param)}です。${refusedValue("数ではない値")}`;
    case "not_an_integer":
      return `${labelOf(param)}は ${allowedText(param)}の整数です。${refusedValue(foundText(why.of.found, unitOf(param)))}`;
    case "not_a_choice":
      return `${labelOf(param)}は ${allowedText(param)}から選びます。${foundText(why.of.found)}は選べません`;
    case "no_such_param":
      return `${KIND_NAMES[why.of.device]} に、${labelOf(param)}はありません`;
    case "not_of_a_pad":
      return `パッドに、${labelOf(param)}はありません`;
    default:
      return why satisfies never;
  }
}
