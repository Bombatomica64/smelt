// Packages whose declarations stand in a folder of their own, behind a condition of
// `exports`, or in `@types`, and one that has none.
import { shout } from "bare";
import { label, type Extra, type Named } from "conditions";
import { side as left } from "conditions/left";
import { half } from "conditions/parts/half";
import { plain } from "conditions/plain";
import { side as right } from "conditions/right";
import { scaled, twice } from "elsewhere";
import { join, pair } from "@scope/deep";
import { echo, later } from "untyped";

const extra: Extra = { tag: "t" };
const named: Named = { name: "n", extra };
console.log(scaled({ size: 2 }, 3).size + 1, twice(4) + 1, (globalThis as any).elsewhereStarted);
console.log(label(named), half(3) + 1, named.extra === extra);
// One declaration file for two files of code.
console.log(left(2) + right(1) + plain("p"));
console.log(shout("a"), pair("x"), join(["p", "q"]));
console.log(echo(named) === named, later(1).length);
