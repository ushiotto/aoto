import { useDriven } from "../hooks/useDriven";
import { useShownValue } from "../hooks/useShownValue";
import { storedNote } from "../logic/driven";
import type { ScreenTarget } from "../logic/mapTargets";
import { Stepper, type StepperProps } from "./Stepper";

interface Props extends Omit<StepperProps, "value" | "hot" | "note" | "map"> {
  map: ScreenTarget;
  value: number;
  show: (value: number) => string;
  /** 0 を超えたら、目立たせる。 */
  warns?: boolean;
}

/** 線が動かすことのある値の、− 値 ＋。動かしているあいだは、いま鳴っている値を見せ、しまってある値はツールチップで言う。 */
export function HeardStepper({ value, show, warns = false, ...rest }: Props) {
  const { overridden } = useDriven(rest.map);
  const { shown, stored } = useShownValue(rest.map, { value, byHand: overridden });
  return (
    <Stepper
      {...rest}
      value={show(shown)}
      hot={warns && shown > 0}
      {...(stored !== null && { note: storedNote(show(stored)) })}
    />
  );
}
