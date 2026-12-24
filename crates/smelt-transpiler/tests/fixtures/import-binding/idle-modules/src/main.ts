import { chunk } from "./chunk.ts";
import { seen } from "./log.ts";
const ready = await Promise.resolve("ready");
console.log(ready, seen(), chunk([1, 2, 3]).join(","));
