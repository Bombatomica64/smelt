import "./lazy.ts";
import fallback, { point, counter, options, nested, widened, keyed, loose, read } from "./state.ts";
import * as state from "./state.ts";
import { spot, inside, rows, again, shift, bump } from "./barrel.ts";
import { shown } from "./shown.ts";
import * as seen from "./seen.ts";
import type { Labelled } from "./shapes.ts";

interface Noted {
  a: number;
  note: string;
}
function annotate(target: Noted): Noted {
  target.note += "!";
  return target;
}

shift(point);
console.log(point.x, spot.x, again.x, state.point.x, read());
const held: Labelled = again;
held.label = "held";
console.log(point.label, held === point, spot === again, state.point === point);
bump(counter);
bump(state.counter);
console.log(counter.k, read());
nested.inner.n = 5;
console.log(inside.inner.n, state.nested.inner === inside.inner, JSON.stringify(inside));
for (const row of rows) {
  row.id *= 2;
}
console.log(state.rows[1].id, rows.length, JSON.stringify(state.rows));
const returned = annotate(widened);
returned.a = 9;
console.log(widened.a, widened.note, returned === widened);
options.depth++;
fallback.code--;
console.log(read(), fallback.text, options.mode);
for (const key in keyed) {
  console.log(key);
}
console.log(Object.keys(point), Object.keys(state.keyed).length);
delete (state.loose as { p?: number }).p;
console.log("p" in loose, JSON.stringify(loose));
console.log(Object.keys(seen).length, seen.whole.w, seen.whole.by);
const { late } = await import("./lazy.ts");
late.l++;
console.log(late.l, late.by);
shown.s++;
console.log(shown.s, shown.by);
export { shown } from "./shown.ts";
