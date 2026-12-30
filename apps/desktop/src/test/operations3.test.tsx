// 画面のどのボタンも、押すと、その操作が書いているとおりのものだけを送ること: 3 組め (src/test/operationPresses.ts)。
import { vi } from "vitest";
import { pressButtons } from "./operationPresses";

vi.mock(import("../api"));

pressButtons(3);
