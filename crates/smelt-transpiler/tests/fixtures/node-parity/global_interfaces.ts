import { one } from "./g.ts";
import { show } from "./h.ts";
import { mine } from "./clash.ts";
const e: Extra = { z: 4 };
function f(x: Extra) { x.z++; x.w = "w"; }
console.log(show(e)); f(e); e.own = { v: 9 };
const b: Box<number> = { value: 2, label() { return "L" + this.value; } };
b.more = [1, 2]; b.value += 1;
const p: Pair = { a: 1, b: e };
const c: Conf = { env: { host: "h", port: 80 } };
c.env.port++;
const g: Mine = { g: 3 };
const l: Deep.Leaf = { n: 1, m: 2 };
console.log(show(e), one, b.label(), b.more.length, p.b.z, c.env.host, c.env.port, g.g, mine, l.n + l.m, [1, 2].map((n) => n * 2).join());
