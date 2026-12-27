import type { ReactNode } from "react";
import { Driven } from "../hooks/useDriven";
import { drives } from "../logic/driven";
import type { View } from "../types";

/** この中のつまみは、いまエンベロープが動かしているか、手が上書きしていれば、そのことを見せる。 */
export const DrivenBy = ({ view, children }: { view: Pick<View, "project" | "playhead">; children: ReactNode }) => (
  <Driven value={drives(view)}>{children}</Driven>
);
