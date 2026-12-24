import type { Both, Base } from "./types.ts";
import { poke, total } from "./use.ts";
interface Extra { e: number }
type All = Both & Extra;
const x: All = { base: "b", more: 1, e: 2 };
poke(x); const b: Base = x; b.base += "?";
console.log(x.base, x.more, x.e, total(x), JSON.stringify(x));
const y: Both = { base: "q", more: 5 }; poke(y); console.log(JSON.stringify(y));
