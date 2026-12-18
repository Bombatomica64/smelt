import { bump, count } from "./a.ts";
import d, { localSnap, snap } from "./b.ts";

bump();
console.log(count, d, snap, localSnap());
