import { typedUses } from "./typed.ts";
import { looseUses } from "./loose.ts";
import { repeated } from "./depot.ts";

console.log(typedUses());
console.log(looseUses());
console.log(repeated(2, "z").join());
