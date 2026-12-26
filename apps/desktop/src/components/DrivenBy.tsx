import type { ReactNode } from "react";
import { Driven } from "../hooks/useDriven";
import { drivenNames } from "../logic/driven";
import type { View } from "../types";

/** この中のつまみは、いまエンベロープが動かしていれば、そのことを見せる。 */
export const DrivenBy = ({ view, children }: { view: Pick<View, "project" | "playhead">; children: ReactNode }) => (
  <Driven value={drivenNames(view)}>{children}</Driven>
);
