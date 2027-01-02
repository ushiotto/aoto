// 画面の操作から、送る Command を作る。線が動かしている値の − / ＋ (src/logic/stepped.ts) は、鳴っている値から動かす。
import type { View } from "../types";
import { commandsOf, type Action, type SentCommand } from "./action";
import { waitsFor, type Hand } from "./hand";
import { targetText } from "./mapWords";
import type { MovingFeed } from "./moving";
import { withHeardAt } from "./stepped";

/** 操作が、`project` に送る Command。`view` は、それを見ている画面。 */
export type Made = (action: Action, project: View["project"], view: View) => readonly SentCommand[];

/** 線が動かしている値の引き方 ({@link MovingFeed})。 */
export type Heard = Pick<MovingFeed, "under" | "numberAt">;
/** 線が動かしているものは、ない: どの値も、しまってある値から動く。 */
export const UNMOVED: Heard = { under: () => () => null, numberAt: () => () => null };

/** `hand` は、いまの手。手の値が答えを待っていれば、鳴っている値ではなく、その値の続き。 */
export const madeFrom =
  (hand: () => Hand, { numberAt }: Heard): Made =>
  (action, project, view) => {
    if (!("stepped" in action)) return commandsOf(action, project);
    const { of } = action;
    const waits = of.type === "device_param" && waitsFor(hand(), of.device.id, of.param);
    const heard = waits ? null : numberAt(view)(targetText(of));
    return commandsOf(action, heard === null ? project : withHeardAt(project, of, heard));
  };
