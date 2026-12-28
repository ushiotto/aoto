import type { ComponentProps } from "react";
import { OpButton } from "./OpButton";

interface Props extends Omit<ComponentProps<typeof OpButton>, "disabled" | "onClick"> {
  title: string;
  /** いまは押せないわけ。押せるなら null。 */
  why: string | null;
  onClick: () => void;
}

/** いまは押せないとき、わけを言うボタン。押せなくても、Tab で移れて、わけが読み上げられる (`disabled` のボタンには、移れない)。 */
export function WhyButton({ why, title, onClick, ...rest }: Props) {
  return (
    <OpButton
      {...rest}
      aria-disabled={why !== null}
      aria-description={why ?? undefined}
      title={why ?? title}
      onClick={() => {
        if (why === null) onClick();
      }}
    />
  );
}
