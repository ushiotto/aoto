import type { ComponentProps } from "react";
import { useTurnOf, type Grasp } from "../hooks/useTurn";
import { padRows } from "../logic/devices";
import { padKey } from "../logic/owner";
import { padLabel } from "../logic/padGrid";
import { setPadParam, setPadSample } from "../logic/pads";
import { PadExit } from "./PadExit";
import { PadKeys } from "./PadKeys";
import { ParamRows } from "./ParamRows";
import { SamplerFace } from "./SamplerFace";

interface Props
  extends Omit<ComponentProps<typeof PadKeys>, "name">, Pick<ComponentProps<typeof SamplerFace>, "view" | "assets"> {
  /** 読み上げの名前の頭 (どのトラックの、どのデバイスか)。 */
  prefix: string;
  grasp: Grasp;
}

/** 選んだパッド 1 枚: 名前と鳴らすノートと強さ、音と波形、鳴らし方の値。 */
export function PadFace({ view, track, pad, assets, prefix, run, grasp }: Props) {
  const turning = useTurnOf(view.project, padKey(pad.id), grasp);
  const name = `${prefix} ${padLabel(view.project, pad)}`;
  return (
    <>
      <PadKeys track={track} pad={pad} name={name} run={run} />
      <PadExit track={track} pad={pad} name={name} run={run} />
      <SamplerFace
        view={view}
        sampler={pad}
        assets={assets}
        turning={turning}
        prefix={name}
        picking={{
          operations: { choose: "pad_sample", clear: "pad_sample" },
          choose: (asset) => {
            run(setPadSample(track, pad, asset));
          },
          clear: () => {
            run(setPadSample(track, pad, null));
          },
        }}
        empty="音を選ぶまで、このパッドは鳴りません"
      />
      <ParamRows
        owner={{ home: pad, set: (param, value) => setPadParam(track, pad, param, value) }}
        rows={padRows()}
        turning={turning}
        prefix={name}
        run={run}
      />
    </>
  );
}
