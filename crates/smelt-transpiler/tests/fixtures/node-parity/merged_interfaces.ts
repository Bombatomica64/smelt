import type { Conf, Shop } from "./conf.ts";
import { Mode, Shape } from "./conf.ts";
function pick(x: number): string; function pick(x: string): number;
function pick(x: number | string): string | number { return typeof x === "number" ? `n${x}` : x.length; }
const c: Conf<number> = { a: 1, b: [2, 3], id: 7, pick, label() { return `L${this.id}`; } };
c.b.push(4); c.c = "set";
const o: Shop.Order = { n: 1, ok: true };
o.n += 1;
console.log(c.a, c.b.join(), c.id, c.label(), c.c, c.pick(3), c.pick("four"), o.n, o.ok, JSON.stringify(o));
interface Local { x: number }
interface Local { y: number }
const l: Local = { x: 1, y: 2 };
function sum(v: Local): number { v.x = 10; return v.x + v.y; }
console.log(sum(l), l.x, Object.keys(l).join());
const opts: Shape.Opts[] = [Shape.unit, { w: 2, ok: false }];
opts[0].w = 10;
console.log(Shape.unit.w, new Shape(true) instanceof Shape, Mode.other(Mode.Fast));
