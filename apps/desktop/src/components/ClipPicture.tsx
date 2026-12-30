import type { ComponentProps } from "react";
import type { Slicing } from "../hooks/useSlicing";
import { useWavePicture } from "../hooks/useWavePicture";
import { ClipWarp } from "./ClipWarp";
import { SliceWave } from "./SliceWave";

export type { Slicing } from "../hooks/useSlicing";

interface Props extends Omit<ComponentProps<typeof ClipWarp>, "picture"> {
  slicing: Slicing;
}

/** 波形と、その上の段: ワープか、切り分け。段を替えても、見ている範囲はそのまま。 */
export function ClipPicture({ slicing, ...props }: Props) {
  const picture = useWavePicture(props.view, props.asset);
  if (!slicing.open) return <ClipWarp {...props} picture={picture} />;
  const { view, clip, asset, turning, prefix } = props;
  return (
    <SliceWave
      view={view}
      clip={clip}
      asset={asset}
      turning={turning}
      prefix={prefix}
      slicing={slicing}
      picture={picture}
    />
  );
}
