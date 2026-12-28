import { mid } from "./mid.ts";
import { side } from "./side.ts";
import { deep } from "./deep.ts";
console.log("main", mid, side, deep);
const again = await import("./mid.ts");
console.log(again.mid);
export {};
