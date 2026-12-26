import { useState, type ComponentProps } from "react";
import { usePresetAim } from "../hooks/usePresetAim";
import type { PresetActions } from "../hooks/usePresets";
import type { DeviceId } from "../types";
import { ChainFace } from "./ChainFace";
import { PresetPicker } from "./PresetPicker";

interface Props extends Omit<ComponentProps<typeof ChainFace>, "root" | "start" | "browse"> {
  presets: PresetActions;
}

/** デバイスの面: チェーンの並びか、開いていれば、プリセットの欄。 */
export function DevicesFace({ presets, ...chain }: Props) {
  const { view, host } = chain;
  const { browsing, browse, close, root } = usePresetAim(host, presets);
  /** 欄を閉じたあとに、開いておくデバイス (当てたもの)。 */
  const [start, setStart] = useState<DeviceId | null>(null);
  if (browsing === null)
    return (
      <ChainFace
        {...chain}
        root={root}
        start={start}
        browse={(device) => {
          setStart(device);
          browse(device);
        }}
      />
    );
  return (
    <PresetPicker
      view={view}
      browsing={browsing}
      presets={presets}
      close={() => {
        setStart(browsing.device?.id ?? start);
        close();
      }}
    />
  );
}
