// One declaration reached directly, through a re-export, and through an alias of the alias.
import type { E } from "./shapes.ts";
import type { Shape } from "./index.ts";
import { grow, total } from "./index.ts";

type Local = Shape;

const seed: E = { k: "n", v: 1 };
const once: Shape = grow(seed);
const twice: Local = grow(once);
console.log(total(twice), JSON.stringify(twice));
if (seed.k === "n") seed.v = 9;
console.log(total(twice), once.k === "g" && once.o === seed);
