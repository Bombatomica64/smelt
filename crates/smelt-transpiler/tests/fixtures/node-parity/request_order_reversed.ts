import { repeated } from "./depot.ts";
import { looseUses } from "./loose.ts";
import { typedUses } from "./typed.ts";

console.log(typedUses());
console.log(looseUses());
console.log(repeated(2, "z").join());
