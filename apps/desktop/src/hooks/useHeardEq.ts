import { useContext, useState, useSyncExternalStore } from "react";
import { BANDS } from "../logic/eqCurve";
import type { KnobParam } from "../logic/chain";
import type { Device } from "../types";
import { Swung } from "./useDriven";
import { Moving } from "./useMoving";

type Eq = Extract<Device, { kind: "eq" }>;

const PARAMS = BANDS.flatMap(({ hz, db, q }) => (db === null ? [hz, q] : [hz, db, q]));
const SWITCHES = BANDS.map(({ on }) => on);
const nowhere = () => () => {};

/** 曲線とハンドルに出す EQ: 線が動かしている値は、いま鳴っている値。掴んでいる値 (`holding`) は、手のもの。`lined` は、線が動かしている値の名前。変わったときだけ、描き直される。 */
export function useHeardEq(device: Eq, holding: readonly KnobParam[]): { device: Eq; lined: readonly string[] } {
  const feed = useContext(Moving)?.feed;
  const { view } = useContext(Swung);
  const text = useSyncExternalStore(feed?.subscribe ?? nowhere, () => {
    if (feed === undefined || view === null) return "";
    const [under, kindAt] = [feed.under(view), feed.kindAt(view)];
    const numbers = PARAMS.flatMap((param) => {
      const own = holding.includes(param) ? null : under(device.id, param);
      return own === null ? [] : [`${param} ${own.value}`];
    });
    const switches = SWITCHES.flatMap((param) => {
      const kind = kindAt(device.id, param);
      return kind === null ? [] : [`${param} ${kind}`];
    });
    return [...numbers, ...switches].join("\n");
  });
  if (text === "") return { device, lined: [] };
  const heard = text.split("\n").map((line) => line.split(" "));
  const values = heard.map(
    ([param = "", value = ""]) => [param, Number.isNaN(Number(value)) ? value : Number(value)] as const,
  );
  return { device: { ...device, ...Object.fromEntries(values) }, lined: values.map(([param]) => param) };
}

/** ハンドルの読み上げ (`said`): 線が動かしていれば、フォーカスのあるあいだ、来たときの値のまま。手で動かせば、手の値。 */
export function useSaidEq(device: Eq, moved: boolean) {
  const [met, setMet] = useState<Eq | null>(null);
  const focus = {
    onFocus: () => {
      setMet(device);
    },
    onBlur: () => {
      setMet(null);
    },
  };
  return { said: (moved ? met : null) ?? device, focus };
}
