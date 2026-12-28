// テスト用のラック。
import type { DeviceId, Rack, RackChain } from "../types";

export const chainOfRack = (id: number, devices: DeviceId[], more: Partial<RackChain> = {}): RackChain => ({
  id,
  name: "",
  gain_db: 0,
  muted: false,
  ...more,
  devices,
});

export const rackOf = (id: number, ...chains: RackChain[]): Rack => ({ id, chains });
