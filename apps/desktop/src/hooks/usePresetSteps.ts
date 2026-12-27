import type { RefObject } from "react";
import { beforeSaving, stepOn, stillThere, type PresetStep } from "../logic/presetSteps";
import { newsPlace } from "../logic/presetNews";
import type { SeenPreset } from "../logic/presets";
import type { PresetAim } from "../logic/presetTrail";
import type { View } from "../types";
import { useBound } from "./useBound";
import { useLanding } from "./useLanding";
import type { PresetActions } from "./usePresets";

/** フォーカスを置くところ: 探す欄、保存のボタン、行のボタン。 */
type Spot = "search" | "save" | { preset: string; operation: "preset_rename" | "preset_delete" };

function findSpot(root: HTMLElement, at: Spot | null): HTMLElement | null {
  const search = root.querySelector<HTMLElement>(".sample-search");
  if (at === "save") return root.querySelector<HTMLElement>("[data-operation=preset_save]");
  if (at === null || at === "search") return search;
  const rows = Array.from(root.querySelectorAll<HTMLElement>("[data-preset]"));
  const row = rows.find((own) => own.dataset["preset"] === at.preset);
  return row?.querySelector<HTMLElement>(`[data-operation=${at.operation}]`) ?? search;
}

export interface PresetSteps {
  /** 欄に付ける。 */
  root: RefObject<HTMLDivElement | null>;
  /** いま打っている・尋ねていること。無ければ null。 */
  step: PresetStep | null;
  /** 保存する名前を打ちはじめる。 */
  name: () => void;
  rename: (preset: string) => void;
  /** 消してよいかを尋ねる。 */
  remove: (preset: string) => void;
  /** 名前を打ち終えた。 */
  commit: (text: string) => void;
  /** 尋ねたことに答えた。`go` なら、置き換える・消す。 */
  answer: (go: boolean) => void;
  /** 打つのをやめた。 */
  cancel: () => void;
  /** 打つ欄の外へ出た。フォーカスは、もう行き先にある。 */
  leave: () => void;
}

/** プリセットの欄の中の、名前を打つ・尋ねる。どのプリセットのことかは、一覧から消えるか、中身が替わったら、そこで終わる。 */
export function usePresetSteps(view: View, aim: PresetAim, presets: PresetActions): PresetSteps {
  const { list, tell } = presets;
  const place = newsPlace(view.document, aim);
  const [step, setStep] = useBound<PresetStep>((held) => stillThere(held, list));
  const { root, land } = useLanding<HTMLDivElement, Spot>(findSpot);
  /** していたことを終えて、フォーカスを `at` に置く。 */
  const end = (at: Spot) => {
    setStep(null);
    land(at);
  };
  const begin = (next: PresetStep | null) => {
    tell(place, null);
    setStep(next);
  };
  const saveAs = (name: string) => {
    const first = name === "" ? null : beforeSaving(name, list);
    // 使えない名前なら、理由を言って、打ち直してもらう。
    if (typeof first === "string") tell(place, { bad: true, texts: [first] });
    else if (first === null) {
      end("save");
      if (name !== "") presets.save(view, { name }, aim);
    } else begin(first);
  };
  const renameTo = (from: SeenPreset, to: string) => {
    end("search");
    if (to !== "" && to !== from.name) presets.rename(view, from, to, aim);
  };
  return {
    root,
    step,
    name: () => {
      begin({ do: "name" });
    },
    rename: (preset) => {
      if (list !== null) begin(stepOn("rename", preset, list));
    },
    remove: (preset) => {
      if (list !== null) begin(stepOn("delete", preset, list));
    },
    commit: (text) => {
      if (step?.do === "rename") renameTo(step, text.trim());
      else saveAs(text.trim());
    },
    answer: (go) => {
      if (step?.do === "replace") {
        end("save");
        if (go) presets.save(view, step, aim);
      } else if (step?.do === "delete") {
        end(go ? "search" : { preset: step.name, operation: "preset_delete" });
        if (go) presets.remove(view, step, aim);
      }
    },
    cancel: () => {
      end(step?.do === "rename" ? { preset: step.name, operation: "preset_rename" } : "save");
    },
    leave: () => {
      setStep(null);
    },
  };
}
