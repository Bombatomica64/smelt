import first from "./default_a.ts";
import { default as second } from "./default_b.ts";
import BoxA from "./class_a.ts";
import BoxB from "./class_b.ts";
import answer from "./value.ts";
import { a as plainA, b as plainB } from "./plain.ts";
import { a, b, c } from "./renamed.ts";
import { a as d, b as e, c as f, a2 } from "./again.ts";

export function uses(): string[] {
  return [
    [first(1), second(2), a2(3), answer].join(" "),
    [new BoxA().tag(), new BoxB().tag()].join(" "),
    [plainA(), plainB(), a(), b(), c(), d(), e(), f()].join(" "),
  ];
}
