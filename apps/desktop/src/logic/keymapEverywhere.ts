// キーの登録簿 (src/logic/keymap.ts) のうち、どこでも効く、取り消し・やり直しと、再生・停止。
import { cmd, key, shiftCmd, type Operation } from "./keyPress";
import { REDO, UNDO } from "./trackCommands";
import { TOGGLE } from "./transport";

export const EVERYWHERE = [
  {
    id: "undo",
    label: "取り消す",
    chords: [cmd("z")],
    areas: ["global"],
    repeat: true,
    produces: { kind: "actions", commands: ["undo"], build: () => [UNDO] },
  },
  {
    id: "redo",
    label: "やり直す",
    chords: [shiftCmd("z")],
    areas: ["global"],
    repeat: true,
    produces: { kind: "actions", commands: ["redo"], build: () => [REDO] },
  },
  {
    id: "play_stop",
    label: "再生する・止める",
    chords: [key(" ")],
    areas: ["global"],
    repeat: false,
    produces: { kind: "actions", commands: ["transport_toggle"], build: () => [TOGGLE] },
  },
] as const satisfies readonly Operation[];
