import { useState, type ComponentProps } from "react";
import { usePresetAim } from "../hooks/usePresetAim";
import type { PresetActions } from "../hooks/usePresets";
import { findLineHost } from "../logic/lineHost";
import type { DeviceId, RackChainId } from "../types";
import { ChainFace } from "./ChainFace";
import { LfoStrip } from "./LfoStrip";
import { PresetPicker } from "./PresetPicker";

interface Props extends Omit<
  ComponentProps<typeof ChainFace>,
  "root" | "start" | "lane" | "browse" | "intoRack" | "ofRack" | "atEnd" | "children"
> {
  presets: PresetActions;
}

/** デバイスの面: チェーンの並びか、開いていれば、プリセットの欄。 */
export function DevicesFace({ presets, ...chain }: Props) {
  const { view, host } = chain;
  const { browsing, browse, close, root } = usePresetAim(host, presets);
  /** 欄を閉じたあとに、開いておくデバイス (当てたもの)。 */
  const [start, setStart] = useState<DeviceId | null>(null);
  /** 同じく、開いておくラックのチェーン (足す先だったもの)。 */
  const [lane, setLane] = useState<RackChainId | null>(null);
  const owner = findLineHost(view.project, host.id);
  if (browsing === null)
    return (
      <ChainFace
        {...chain}
        root={root}
        start={start}
        lane={lane}
        browse={(device) => {
          setStart(device);
          browse({ device });
        }}
        intoRack={(into) => {
          setStart(null);
          browse({ device: null, into });
        }}
        ofRack={(rack) => {
          setStart(null);
          browse({ device: null, rack });
        }}
        atEnd={() => {
          setStart(null);
          browse({ device: null, into: "end" });
        }}
      >
        {owner && <LfoStrip view={view} track={owner} run={chain.run} />}
      </ChainFace>
    );
  return (
    <PresetPicker
      view={view}
      browsing={browsing}
      presets={presets}
      close={() => {
        setStart(browsing.opens ?? start);
        setLane(browsing.lane);
        close();
      }}
    />
  );
}
