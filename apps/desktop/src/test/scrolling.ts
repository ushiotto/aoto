import { vi } from "vitest";

/** jsdom にはない (並べた大きさがないので、送るものもない)。呼ばれたことだけを覚える。 */
export const scrollIntoView = vi.fn<(this: Element) => void>();
