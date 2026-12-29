// ラック 1 つのプリセットを当てる・チェーンの末尾に足す、アプリ役。
import type { Project, Rack, Track } from "../types";
import { saturatorDevice } from "./deviceFixtures";

const onTrack = (current: Project, on: number, change: (track: Track) => Track): Project => ({
  ...current,
  tracks: current.tracks.map((own) => (own.id === on ? change(own) : own)),
});

/** ラック `rack` を入れ替える: ラックも、中のチェーンもデバイスも、新しい ID になる。 */
export const withRackReplaced = (current: Project, on: number, rack: number, fresh: () => number): Project =>
  onTrack(current, on, (track) => {
    const passed = new Map<number, number>();
    const renewed = (id: number): number => {
      const next = fresh();
      passed.set(id, next);
      return next;
    };
    const again = (own: Rack): Rack => ({
      ...own,
      id: fresh(),
      chains: own.chains.map((chain) => ({
        ...chain,
        id: fresh(),
        devices: chain.devices.map((id) => renewed(id)),
      })),
    });
    const racks = (track.racks ?? []).map((own) => (own.id === rack ? again(own) : own));
    const devices = track.devices.map((device) => ({ ...device, id: passed.get(device.id) ?? device.id }));
    return { ...track, racks, devices };
  });

/** チェーンの末尾に、デバイスを 1 つ足す。 */
export const withDeviceLast = (current: Project, on: number, fresh: () => number): Project =>
  onTrack(current, on, (track) => ({ ...track, devices: [...track.devices, saturatorDevice({ id: fresh() })] }));
