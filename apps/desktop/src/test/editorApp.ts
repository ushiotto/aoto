// つまみの値の性質テスト (src/test/editorWorld.ts) の、アプリ役と CLI 役: 前提を確かめて実行し、履歴を合言葉でまとめる。
import type { SentCommand } from "../logic/action";
import type { KnobParam } from "../logic/chain";
import { findDevice } from "../logic/devices";
import { findKnobs, withValues } from "../logic/knobs";
import { sendKey, type Owner } from "../logic/owner";
import type { Outcome } from "../logic/refusal";
import type { DeviceId, Project, Request, View } from "../types";
import { eqDevice, saturatorDevice } from "./deviceFixtures";
import { bus, project, track, view } from "./fixtures";
import { tempoAtStart } from "../logic/timed";

/** 値 1 つの名前 (持ち主とパラメータの組)。 */
export const nameOf = (owner: Owner, param: KnobParam) => `${owner}:${param}`;

/** 値の書き換えが、どの操作から出たか。 */
export interface Origin {
  /** ドラッグの名前 (刻みや既定値なら null)。 */
  grip: string | null;
  /** その操作を始めた時と、そのとき画面に出ていた revision。 */
  began: number;
  saw: number;
  /** この値を頼んだ時。 */
  made: number;
  touches: readonly string[];
}

/** 履歴の 1 段。 */
interface Entry {
  before: Project;
  /** まとまる条件: 合言葉と、書き換えた値。まとまらない編集は null。 */
  merges: string | null;
  grips: Set<string>;
}

export const START = view({
  project: project({
    tracks: [
      track({
        devices: [...track().devices, eqDevice(), saturatorDevice()],
        sends: [{ to: 20, level_db: 0, pre: false }],
      }),
      bus("return"),
    ],
  }),
});

/** 画面が送る形の Command だけを取り出す (アプリ役は、画面からの依頼しか受けない)。 */
function screenCommand(command: Extract<Request, { op: "dispatch" }>["command"]): SentCommand[] {
  if (command.type === "send_set") {
    const { track: from, to } = command;
    return typeof from === "number" || typeof to === "number" ? [] : [{ ...command, track: from, to }];
  }
  if (command.type !== "device_set_param" && command.type !== "device_set_bypass") return [];
  const { track: on, device } = command;
  return typeof on === "number" || typeof device === "number" || "pad" in device
    ? []
    : [{ ...command, track: on, device }];
}

function change(song: Project, command: SentCommand): Project {
  if (command.type === "send_set") {
    const values = [{ param: "level_db", value: Math.fround(command.level_db) }] as const;
    return withValues(song, [{ owner: sendKey(command.track.id, command.to.id), values }]);
  }
  if (command.type !== "device_set_param" && command.type !== "device_set_bypass") return song;
  // アプリは 32-bit float で持つ。
  const fields =
    command.type === "device_set_bypass"
      ? { bypassed: command.bypassed }
      : { [command.param]: typeof command.value === "number" ? Math.fround(command.value) : command.value };
  const home = "pad" in command.device ? null : command.device.id;
  const tracks = song.tracks.map((one) => ({
    ...one,
    devices: one.devices.map((device) => (device.id === home ? { ...device, ...fields } : device)),
  }));
  return { ...song, tracks };
}

export function valueIn(song: Project, owner: Owner, param: KnobParam): number | null {
  const value = findKnobs(song, owner)?.read(param);
  return value === undefined ? null : Math.fround(value);
}

const refused = (kind: "stale" | "rejected"): Outcome => ({ ok: false, refusal: { kind, message: kind } });

/** アプリ。破られた決まりを `problems` に足す。CLI が変えたら `tell` に表示を渡す。 */
export function editorApp(problems: string[], tell: (changed: View) => void) {
  const undo: Entry[] = [];
  const now: { view: View; gesture: string | null } = { view: START, gesture: null };
  /** CLI が、その値を最後に変えた revision。 */
  const foreign = new Map<string, number>();
  /** ドラッグごとの、Undo の段の数。 */
  const steps = new Map<string, number>();
  const counts = { merged: 0, foreign: 0 };

  const advance = (song: Project, gesture: string | null, by = 1): Outcome => {
    now.gesture = gesture;
    now.view = {
      ...now.view,
      project: song,
      revision: now.view.revision + by,
      sequence: String(BigInt(now.view.sequence) + 1n),
    };
    return { ok: true, view: now.view };
  };

  const record = (commands: readonly SentCommand[], gesture: string | null, origin: Origin | undefined) => {
    const before = now.view.project;
    const grip = origin?.grip ?? "keys";
    const merges = gesture === null ? null : `${gesture} ${origin?.touches.join(" ")}`;
    const last = undo.at(-1);
    if (merges !== null && last?.merges === merges && now.gesture === gesture) {
      counts.merged += 1;
      last.grips.add(grip);
    } else {
      undo.push({ before, merges, grips: new Set([grip]) });
      steps.set(grip, (steps.get(grip) ?? 0) + 1);
    }
    let song = before;
    for (const command of commands) song = change(song, command);
    return advance(song, gesture);
  };

  /** CLI が、中身を `song` にした。`names` は、変わった値。 */
  const outside = (song: Project, names: readonly string[]) => {
    counts.foreign += 1;
    undo.push({ before: now.view.project, merges: null, grips: new Set() });
    advance(song, null);
    for (const name of names) foreign.set(name, now.view.revision);
    tell(now.view);
  };

  return {
    now,
    steps,
    counts,
    shared: () => undo.some(({ grips }) => grips.size > 1),
    /** 依頼を実行する。 */
    perform(request: Request, origin: Origin | undefined): Outcome {
      const { project: song, revision } = now.view;
      if ("expected_revision" in request && request.expected_revision !== revision) return refused("stale");
      if (request.op === "save") return advance(song, null, 0);
      if (request.op !== "dispatch" && request.op !== "batch") return refused("rejected");
      const commands = request.op === "dispatch" ? [request.command] : request.commands;
      if (commands[0]?.type === "undo") {
        const last = undo.pop();
        return last === undefined ? refused("rejected") : advance(last.before, null);
      }
      const own = commands.flatMap((command) => screenCommand(command));
      if (
        own.some(
          (command) =>
            "device" in command && !("pad" in command.device) && findDevice(song, command.device.id) === null,
        )
      )
        return refused("rejected");
      for (const name of origin?.touches ?? []) {
        if ((foreign.get(name) ?? 0) > (origin?.saw ?? 0)) problems.push(`overwrote someone else's ${name}`);
      }
      return record(own, request.gesture ?? null, origin);
    },
    /** CLI が、値を 1 つ変えた。 */
    set(owner: Owner, param: KnobParam, value: number) {
      const { project: song } = now.view;
      const found = findKnobs(song, owner);
      if (found === null || valueIn(song, owner, param) === Math.fround(value)) return;
      outside(change(song, found.set(param, value)), [nameOf(owner, param)]);
    },
    /** CLI が、つまみとは関係のないものを変えた。 */
    unrelated() {
      const { project: song } = now.view;
      outside({ ...song, tempo: tempoAtStart(song) + 1 }, []);
    },
    /** CLI が、デバイスを抜いた。 */
    pull(device: DeviceId) {
      const { project: song } = now.view;
      if (findDevice(song, device) === null) return;
      const without = song.tracks.map((one) => ({ ...one, devices: one.devices.filter(({ id }) => id !== device) }));
      outside({ ...song, tracks: without }, []);
    },
  };
}
