import type * as M from "./m.ts";
const m = require("./m.ts");
const P = require("./v.cts");
const show = (x: unknown) => { console.log(typeof x, (x as { name?: string }).name); };
show(P); show(m.Shape); show(m.up); show(m.same); show(require("./fn.cts"));
console.log(typeof m.missing, m.missing === undefined, m.missing?.deep);
try { m.missing(); } catch (e) { console.log((e as Error).name); }
const o = require("./anon.cts");
console.log(o.a, o.f(2), o.zero);
const { f } = require("./anon.cts"); console.log(f(5));
const build = require("./fn.cts"); console.log(build(3), [1, 2].map(build));
console.log(require("./fn.cts")(4));

