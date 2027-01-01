// ラックを直す操作の、答え合わせ。答え (src/test/rules/) は、本物の Command を実行したもの
// (crates/aoto-harness/tests/window_rules.rs)。落ちたら、アプリの決まりが正しい: src/logic/ の側を直す。
import { expect, it, test } from "vitest";
import { findHost, type ChainHost } from "../logic/host";
import {
  addRefusal,
  canGroup,
  chainRemoveRefusal,
  duplicateRefusal,
  groupRefusal,
  ungroupRefusal,
} from "../logic/rackEdit";
import { racksOf } from "../logic/racks";
import { PROJECT as RACKS, RACK_EDITS } from "./rules/rackEdits";

type Edit = (typeof RACK_EDITS)[number];
const none = "操作が見えない";

const hostOf = (id: ChainHost["id"]): ChainHost => {
  const host = findHost(RACKS, id);
  if (host === undefined) throw new Error(`no host ${id}`);
  return host;
};
const oneOf = <T extends { id: number }>(all: readonly T[], id: number): T => {
  const found = all.find((own) => own.id === id);
  if (found === undefined) throw new Error(`nothing has the ID ${id}`);
  return found;
};
/** ラックを直す操作 1 つを、画面が断る言葉。断らないなら null。 */
function rackWords(edit: Edit): string | null {
  const host = hostOf(edit.host);
  if (edit.rule === "group") {
    const device = oneOf(host.devices, edit.device);
    return canGroup(host, device) ? groupRefusal(host, device) : none;
  }
  const rack = oneOf(racksOf(host), edit.rack);
  if (edit.rule === "ungroup") return ungroupRefusal(host, rack);
  if (edit.rule === "add") return addRefusal(rack);
  const chain = oneOf(rack.chains, edit.chain);
  return edit.rule === "remove" ? chainRemoveRefusal(rack, chain) : duplicateRefusal(host, rack, chain);
}
const RACK_WORDS: Readonly<Record<string, string>> = {
  "Rack.Grouped": none,
  "Rack.NotGrouped": none,
  "Rack.KeyedAlready": "先に Key を外して",
  "Rack.TooManyRacks": "ラックは 4 つまで",
  "Rack.Parallel": "本あり、ほどくと",
  "Rack.NotAtUnity": "先に、0 dB に",
  "Rack.Silenced": "先に、ミュートを外して",
  "Rack.Bypassed": "先に、ラックのバイパスを外して",
  "Rack.TooManyLines": "の線が 33 本になります (32 本まで)",
  "Rack.TooManyChains": "チェーンは 4 本まで",
  "Rack.OnlyChain": "最後の 1 本は消せません",
  "Rack.LastDevices": "デバイスのある最後のチェーン",
  "Rack.TooManyMacroTargets": "の先が、複製のぶんで 8 個を超えます",
  "Chain.Full": "音源のほかに 15 個まで",
};

it.each(RACK_EDITS.filter(({ refused }) => refused !== null))("a rack refuses to $rule: $refused", (edit) => {
  expect(rackWords(edit)).toContain(RACK_WORDS[String(edit.refused)]);
});

test("a rack edit the app takes is offered without a reason against it", () => {
  const offered = RACK_EDITS.filter(({ refused }) => refused === null);
  expect(offered.filter((edit) => rackWords(edit) !== null)).toEqual([]);
});
