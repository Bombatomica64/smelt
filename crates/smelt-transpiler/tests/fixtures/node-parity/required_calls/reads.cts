import type * as M from "./m.ts";
console.log("use runs");
const m = require("./m.ts");
console.log(m.a, m.count, m.up(2), m.count);
const s = new m.Shape(4);
console.log(s.area(), m.same("x"), m.list.length);
const { a, up, Shape: Sh } = require("./m.ts");
console.log(a + 1, up(3), new Sh(5).area(), m.count);
function lazy(): string { const d = require("./d.ts"); return d.named + d.default; }
console.log("before d");
console.log(lazy(), lazy());
console.log(require("./d.ts").named);
const typed = require("./m.ts") as typeof M;
console.log(typed.a, typed.list.map((n) => n + 1));
const Point = require("./v.cts");
console.log(new Point(3).twice());
console.log(m === require("./m.ts"), Object.keys(require("./d.ts")));
let late: typeof M | undefined;
function get(): typeof M { late ??= require("./m.ts") as typeof M; return late; }
console.log(get().up(1));
const path = require("node:path");
console.log(path.join("a", "b"));
const whole = require("./d.ts");
console.log(whole.named);
const show = (x: unknown) => console.log(typeof x, x !== null);
show(whole); show(require("./v.cts"));

var old = require("./m.ts"), n = 3;
console.log(old.count + n, typeof old, old ? 1 : 2, typeof old.missing, old["a"]);
const { default: seven, missing = 5 } = require("./d.ts"); console.log(seven, missing);
if (n > 2) require("./last.ts");
const j: { named: string } = require("./d.ts"); console.log(j.named);
