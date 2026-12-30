import { useState } from "react";

/** この部品が現れた時刻 (1970-01-01 UTC からのミリ秒)。描き直しても変わらない。 */
export function useOpenedAt(): number {
  const [at] = useState(() => Date.now());
  return at;
}
