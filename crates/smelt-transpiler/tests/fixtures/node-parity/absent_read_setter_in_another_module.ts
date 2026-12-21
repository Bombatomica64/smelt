// A module `let` assigned only by an exported setter, read through an exported
// getter: the walk follows `setLevel(3)` into the other module, so the read
// after it is proven, and a namespace import's call and read are followed too.
import { setLevel, getLevel } from "./state.ts";
import * as state from "./state.ts";

setLevel(3);
console.log(getLevel());
state.setLevel(4);
console.log(state.level + 1);
