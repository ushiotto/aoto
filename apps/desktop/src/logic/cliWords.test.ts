import { expect, test } from "vitest";
import { audioWords, quote } from "./cliWords";

test("a word is quoted only when the shell would read it differently", () => {
  expect(["a/b-1.wav", "3/4", "+2"].map((word) => quote(word))).toEqual(["a/b-1.wav", "3/4", "+2"]);
  expect(quote("Main Bass")).toBe("'Main Bass'");
  expect(quote("it's")).toBe("'it'\\''s'");
});

test("only the audio settings that change are written", () => {
  expect(audioWords({ buffer: "default" })).toEqual(["--buffer", "default"]);
  expect(
    audioWords({ device: { id: "USB Audio" }, sample_rate: { hz: 96_000 }, buffer: { frames: 256 }, pair: "3/4" }),
  ).toEqual(["--device", "'USB Audio'", "--sample-rate", "96000", "--buffer", "256", "--channels", "3/4"]);
});
