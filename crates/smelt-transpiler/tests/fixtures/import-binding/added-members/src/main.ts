import { boxed, named, Tree } from "./b.ts";
import { grow, weigh } from "./c.ts";
import { describe, type Options } from "liba";
declare module "liba" { interface Options { extra?: string } }
const b = boxed(4);
b.size += 2;
const p = named(3);
weigh(p);
const t = new Tree<string>();
grow(t, "x");
grow(t, "y");
const o: Options = { a: 1, extra: "e" };
o.extra += "!";
console.log(b.value, b.size, b.tag, b.show(9), p.label, p.x, p.weight);
console.log(t.last, t.items.length, new Tree<string>().last);
console.log(describe(o), o.extra);
