// デバイスチェーンの欄のテストの土台: 値の書き換え・並べ替え・足す・消すを、本物と同じ前提の確かめ方で中身に当てるアプリ役。
import { act, fireEvent, screen, within } from "@testing-library/react";
import { vi } from "vitest";
import type { Command, Device, Project, Rack, Request, View } from "../types";
import { answering, holdNextAnswer, renderApp, requests, serve } from "./appHarness";
import { tick } from "./closeHarness";
import { chordDevice, eqDevice, saturatorDevice } from "./deviceFixtures";
import { project, track, view } from "./fixtures";
import { withDeviceLast, withRackReplaced } from "./rackPresetRole";
import { applyRack, isRackCommand, placedIn } from "./rackRole";

/** 音源、歪み、クラッシャー、フィルター、音量、EQ (1006)、サチュレーター (1007)。 */
export const CHAIN: readonly Device[] = [...track().devices, eqDevice(), saturatorDevice()];

type Change = (devices: Device[]) => Device[];
type Placed = (racks: readonly Rack[], devices: readonly Device[]) => Rack[];
/** 足すエフェクトの ID。 */
export const ADDED = 2000;
const withDevices = (current: Project, id: number, change: Change, placed: Placed): Project => ({
  ...current,
  tracks: current.tracks.map((one) => {
    if (one.id !== id) return one;
    const devices = change(one.devices);
    return { ...one, devices, ...(one.racks && { racks: racksAfter(placed(one.racks, devices), devices) }) };
  }),
});
/** 並べ替え・消したあとの表: デバイスはチェーンの順で、最後の 1 つが消えたラックは消える。 */
const racksAfter = (racks: readonly Rack[], devices: readonly Device[]): Rack[] =>
  racks
    .map(({ chains, ...rest }) => ({
      ...rest,
      chains: chains.map((chain) => ({
        ...chain,
        devices: devices.map((device) => device.id).filter((device) => chain.devices.includes(device)),
      })),
    }))
    .filter(({ chains }) => chains.some((chain) => chain.devices.length > 0));
const withMaster = (current: Project, change: (devices: Device[]) => Device[]): Project => ({
  ...current,
  master: { ...current.master, devices: change(current.master.devices) },
});

const idOf = (target: unknown): number =>
  typeof target === "object" && target !== null && "id" in target && typeof target.id === "number" ? target.id : -1;

function apply(current: Project, command: Command): Project {
  if (isRackCommand(command)) {
    if (command.track === "master") return { ...current, master: applyRack(current.master, command) };
    const on = idOf(command.track);
    return { ...current, tracks: current.tracks.map((one) => (one.id === on ? applyRack(one, command) : one)) };
  }
  if (!("device" in command) && command.type !== "device_insert") return current;
  const at = "device" in command ? idOf(command.device) : -1;
  const change = (devices: Device[]): Device[] => {
    switch (command.type) {
      case "device_set_param":
        // アプリは 32-bit float で持つ。
        return devices.map((device) =>
          device.id === at
            ? {
                ...device,
                [command.param]: typeof command.value === "number" ? Math.fround(command.value) : command.value,
              }
            : device,
        );
      case "device_set_bypass":
        return devices.map((device) => (device.id === at ? { ...device, bypassed: command.bypassed } : device));
      case "device_remove":
        return devices.filter((device) => device.id !== at);
      case "device_move": {
        const others = devices.filter((device) => device.id !== at);
        return others.toSpliced(command.position - 1, 0, ...devices.filter((device) => device.id === at));
      }
      case "device_set_key":
        return devices.map((device) =>
          device.id === at && device.kind === "compressor"
            ? { ...device, key: command.source === null ? null : idOf(command.source) }
            : device,
        );
      case "device_insert":
        return devices.toSpliced(
          command.position - 1,
          0,
          command.kind === "chord" ? chordDevice({ id: 2001 }) : saturatorDevice({ id: ADDED }),
        );
      default:
        return devices;
    }
  };
  const into = command.type === "device_move" || command.type === "device_insert" ? command.chain : undefined;
  const placed: Placed = (racks, devices) => placedIn(racks, devices, at === -1 ? ADDED : at, into);
  return command.track === "master"
    ? withMaster(current, change)
    : withDevices(current, idOf(command.track), change, placed);
}

let loads = 3000;
const fresh = (): number => {
  loads += 1;
  return loads;
};

/**
 * プリセットを当てたあとの中身。ラックのチェーンが先なら、そのいちばんうしろに 1 つ増える。`none` なら、末尾に。違えば、入れ替えたものだけ (チェーンなら、音源の
 * ほかすべて) が、新しい ID になる。
 */
export function loadedInto(current: Project, load: Extract<Request, { op: "preset_load" }>): Project {
  const { track: on, chain: into, replaces } = load;
  const lane = typeof into === "object" ? idOf(into.chain) : null;
  const swapped = (devices: Device[]): Device[] =>
    devices.map((device) => {
      if (replaces === undefined ? device.kind === "instrument" : device.id !== idOf(replaces)) return device;
      loads += 1;
      return { ...device, id: loads };
    });
  if (load.replaces_rack !== undefined) return withRackReplaced(current, idOf(on), idOf(load.replaces_rack), fresh);
  if (into === "none") return withDeviceLast(current, idOf(on), fresh);
  if (lane === null) return withDevices(current, idOf(on), swapped, (racks) => [...racks]);
  loads += 1;
  const added = saturatorDevice({ id: loads });
  const chains = current.tracks.flatMap(({ racks = [] }) => racks.flatMap((rack) => rack.chains));
  const until = chains.slice(0, chains.findIndex(({ id }) => id === lane) + 1).flatMap(({ devices }) => devices);
  const change = (devices: Device[]) =>
    devices.toSpliced(devices.findIndex(({ id }) => id === until.at(-1)) + 1, 0, added);
  return withDevices(current, idOf(on), change, (racks, devices) => placedIn(racks, devices, added.id, into));
}

/** 依頼が運ぶ Command。 */
function commandsIn(request: Request): readonly Command[] {
  if (request.op === "dispatch") return [request.command];
  return request.op === "batch" || request.op === "touch" ? request.commands : [];
}

/** 依頼を中身に当てる。前提が違えば、`stale` で断る。放したことだけの `touch` は、本物と同じく、revision を前提にしない。 */
export function chainApp(request: Request, current: View) {
  if (request.op === "touch" && request.grip.type === "released") return {};
  if (!("expected_revision" in request) || request.expected_revision !== current.revision)
    return { kind: "stale" as const, message: `revision is ${current.revision}` };
  const revision = current.revision + 1;
  const commands = commandsIn(request);
  if (commands.length === 0) return {};
  return { project: commands.reduce((song, command) => apply(song, command), current.project), revision };
}

/** 値の書き換えは断り、ほかの依頼は {@link chainApp} のとおりに答える。 */
export const refusingValues = (request: Request, current: View) =>
  commandsIn(request).some((command) => command.type === "device_set_param")
    ? { kind: "rejected" as const, message: "no" }
    : chainApp(request, current);

/** 1 つめのトラック (Bass) のチェーンの欄を開いた画面。 */
export async function openChain(devices: readonly Device[] = CHAIN) {
  serve(view({ project: project({ tracks: [track({ devices: [...devices] }), track({ id: 11, name: "Drums" })] }) }));
  answering(chainApp);
  const user = await renderApp();
  await user.click(screen.getByRole("button", { name: "Bass のデバイスチェーン" }));
  return user;
}

export const panel = () => within(screen.getByRole("region", { name: "デバイスチェーン" }));
export const dial = (name: string) => panel().getByRole("slider", { name });
/** 読み上げられる値。 */
export const spoken = (name: string) => dial(name).getAttribute("aria-valuetext");
export const press = (name: string) => fireEvent.click(panel().getByRole("button", { name }));
/** EQ を開いて、ハンドルを返す。枠は 300 × 120 px。 */
export async function handleOf(name: string) {
  const user = await openChain();
  press("Bass 6 EQ");
  const handle = dial(`Bass 6 EQ ${name}`);
  vi.spyOn(handle.parentElement ?? handle, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, 300, 120));
  return { user, handle };
}
/** 欄に並んでいるデバイス (見出しの文字)。 */
export const order = () =>
  panel()
    .getAllByRole("listitem")
    .map((item) => item.querySelector(".device-name")?.textContent ?? "?");

export const POINTER = { button: 0, pointerId: 5 };
export const down = (target: Element, x: number, y = 0, more: object = {}) =>
  fireEvent.pointerDown(target, { ...POINTER, clientX: x, clientY: y, ...more });
export const move = (target: Element, x: number, y = 0, more: object = {}) =>
  fireEvent.pointerMove(target, { ...POINTER, clientX: x, clientY: y, ...more });
export const up = (target: Element, x: number, y = 0, more: object = {}) =>
  fireEvent.pointerUp(target, { ...POINTER, clientX: x, clientY: y, ...more });

/** 送った値の書き換え: `パラメータ=値` と、そのジェスチャーの合言葉。 */
export const turnsSent = () =>
  requests().flatMap((request) => {
    const values = commandsIn(request).flatMap((command) =>
      command.type === "device_set_param" ? [`${command.param}=${String(command.value)}`] : [],
    );
    return values.length === 0
      ? []
      : [{ values: values.join(" "), gesture: "gesture" in request ? request.gesture : undefined }];
  });

/** 送った依頼の答えが、画面に出そろうまで待つ。 */
export const settled = () => act(() => tick());

/** 次の答えを止める。戻り値を待つと、止めていた答えが届いて、続きの依頼まで片付く。 */
export function hold() {
  const deliver = holdNextAnswer();
  return async () => {
    await settled();
    deliver();
    await settled();
  };
}

/** 下の帯の、いちばん新しい編集があとに残したことのことわり。 */
export const aftermath = () => document.querySelector(".status .aftermath")?.textContent;
