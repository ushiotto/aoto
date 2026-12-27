import type { ReactNode } from "react";
import { Driven, Swung } from "../hooks/useDriven";
import { drives } from "../logic/driven";
import { swingsOf } from "../logic/swing";
import type { View } from "../types";

/** この中のつまみは、いまエンベロープが動かしているか、手が上書きしているか、LFO が揺らしていれば、そのことを見せる。 */
export const DrivenBy = ({ view, children }: { view: View; children: ReactNode }) => (
  <Driven value={drives(view)}>
    <Swung value={{ view, swings: swingsOf(view) }}>{children}</Swung>
  </Driven>
);
