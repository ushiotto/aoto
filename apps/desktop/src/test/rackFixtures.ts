// テスト用のラック。
import type { DeviceId, Macro, Rack, RackChain } from "../types";

export const chainOfRack = (id: number, devices: DeviceId[], more: Partial<RackChain> = {}): RackChain => ({
  id,
  name: "",
  gain_db: 0,
  muted: false,
  ...more,
  devices,
});

export const rackOf = (id: number, ...chains: RackChain[]): Rack => ({ id, chains });

export const macroOf = (id: number, targets: Macro["targets"] = [], more: Partial<Macro> = {}): Macro => ({
  id,
  name: "",
  value: 0,
  ...more,
  targets,
});
