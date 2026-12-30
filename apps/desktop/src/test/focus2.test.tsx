// フォーカスのあった部品が消えても、フォーカスは画面に残ること: 画面の 2 組め (src/test/focusSweep.ts)。
import { vi } from "vitest";
import { sweepFocus } from "./focusSweep";

vi.mock(import("../api"));

sweepFocus(2);
