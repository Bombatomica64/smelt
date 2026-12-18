import { table, has, flags, hasFlag } from "./table.ts";
import { add, drop } from "./writer.ts";
console.log(has("a"), has("b"), "b" in table);
add();
console.log(has("a"), has("b"), "a" in table, "b" in table);
console.log(hasFlag("on"), "on" in flags);
drop(flags, "on");
console.log(hasFlag("on"), "on" in flags);
