// 値の欄 1 つが、鳴っている値を見せて、しまってある値を言い、1 段が、鳴っている値から動くか。
import { act, fireEvent } from "@testing-library/react";
import { nameOf } from "../logic/driven";
import { nudged, positionOf } from "../logic/paramValue";
import type { Command, ParamValue } from "../types";
import { DOC, requests } from "./appHarness";
import { settled } from "./chainHarness";
import type { Lined } from "./linedValues";
import { tellMoving } from "./movingScreens";
import { present } from "./present";

/** 割り当ての先の名前が `name` の部品。 */
const named = (name: string) =>
  Array.from(document.querySelectorAll<HTMLElement>("[data-map]")).filter((one) => one.dataset["map"] === name);

/** 送った値の、最後のもの。 */
const sent = (): ParamValue | undefined =>
  requests()
    .flatMap((request): readonly Command[] => {
      if (request.op === "dispatch") return [request.command];
      return "commands" in request ? request.commands : [];
    })
    .flatMap((command): ParamValue[] => {
      if (command.type === "master_set_volume") return [command.volume_db];
      if (command.type === "send_set") return [command.level_db];
      return "value" in command && typeof command.value !== "boolean" ? [command.value] : [];
    })
    .at(-1);

const press = async (button: HTMLElement) => {
  fireEvent.click(button);
  await settled();
};
/** チェーンの `at` 番め (0 始まり) のデバイスを開く。もう開いていれば、そのまま。 */
export async function openFace(at: number) {
  const headings = document.querySelectorAll<HTMLElement>("[aria-expanded]");
  const own = Array.from(headings).find(({ ariaLabel }) => (ariaLabel ?? "").startsWith(`Bass ${at + 1} `));
  if (present(own).ariaExpanded !== "true") await press(present(own));
}

const unless = (ok: boolean, what: string) => (ok ? [] : [what]);

/** 選ぶもの: 選択欄か、切・入の押しボタン。 */
async function kindFaults(field: HTMLElement, { heard, stored }: Lined) {
  if (field instanceof HTMLSelectElement) return unless(field.value === heard, `shows ${field.value}`);
  const shown = unless((field.ariaPressed === "true") === (heard === "enabled"), "shows the stored side");
  await press(field);
  return [...shown, ...unless(sent() === stored, `a press sends ${String(sent())}`)];
}

/** つまみ。 */
async function dialFaults(field: HTMLElement, param: NonNullable<Lined["param"]>, heard: number) {
  const now = Number(field.ariaValueNow);
  const shown = unless(now > heard - 1e-3 && now < heard + 1e-3, `shows ${now}`);
  act(() => {
    field.focus();
  });
  fireEvent.keyDown(field, { key: "ArrowUp" });
  await settled();
  return [...shown, ...unless(sent() === nudged(param, heard, 1, false), `a step goes to ${String(sent())}`)];
}

/** − 値 ＋。1 段の幅は値ごとに違うので、鳴っている値のすぐ上かだけを見る。`before` は、線の値が届く前の数。 */
async function stepperFaults(field: HTMLElement, { param, heard }: Lined, before: string) {
  const value = present(field.querySelector("strong"));
  const shown = [
    ...unless(value.textContent !== before, `still shows ${before}`),
    ...unless(value.title.includes(`しまってある値は ${before}。`), `does not name ${before}: ${value.title}`),
  ];
  await press(present(field.querySelectorAll("button")[1]));
  const at = (own: unknown) => positionOf(present(param), Number(own));
  const step = at(sent()) - at(heard);
  return [...shown, ...unless(step > 0 && step < 0.35, `a step goes to ${String(sent())}`)];
}

async function faultsIn(field: HTMLElement, one: Lined, before: string | undefined) {
  if (before !== undefined) return stepperFaults(field, one, before);
  const noted = unless(field.title.includes("しまってある値"), `does not name the stored value: ${field.title}`);
  const { param, heard } = one;
  const more = param === null || typeof heard !== "number" ? kindFaults(field, one) : dialFaults(field, param, heard);
  return [...noted, ...(await more)];
}

/** `all` に線の値を届けて、そのどの欄も確かめる。合わないところの、わけのすべて。欄のない値も、合わない。 */
export async function heardFaults(all: readonly Lined[]): Promise<readonly string[]> {
  const places = all.map((one) => {
    const name = nameOf(one.target.track, one.target.target);
    const fields = named(name).map((field) => ({ field, before: field.querySelector("strong")?.textContent }));
    return { one, name, fields };
  });
  const [targets, values] = [all.map(({ target }) => target), all.map(({ heard }) => heard)];
  await tellMoving({ document: DOC, list: 1, targets, values });
  // 前の欄の答えが届いてから、次を押す。
  return places.reduce<Promise<readonly string[]>>(async (found, { one, name, fields }) => {
    const before = await found;
    if (fields.length === 0) return [...before, `${name}: no field`];
    return fields.reduce<Promise<readonly string[]>>(
      async (own, { field, before: number }) => [
        ...(await own),
        ...(await faultsIn(field, one, number ?? undefined)).map(
          (fault) => `${name} (heard ${String(one.heard)}): ${fault}`,
        ),
      ],
      Promise.resolve(before),
    );
  }, Promise.resolve([]));
}
