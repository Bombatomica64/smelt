// A package with only JavaScript and declarations. `unused` names something that is not
// there: it is not compiled, and its module still runs.
import standard, { Gauge, area, joined, keep, log, pick, shape, spare, sumAll, total, widest } from "measure";
import type { Shape } from "measure";

console.log(log, (globalThis as any).measureLoaded);
console.log(total([1, 2, 3]) + 1, area({ width: 4 }), area({ width: 4, height: 3 }));
console.log(sumAll(1, 2), sumAll(1, 2, 3), pick("x", "y").length, spare(1, 2));
console.log(joined("a", "b", "c"), joined("a"));

const gauge = new Gauge(4);
console.log(gauge.grow(2).grow(1).value, gauge.half, String(gauge), Gauge.of(2).half);

// What goes through the package is the same object on both sides.
const list = [1, 2];
keep(list).push(3);
console.log(list, keep(list) === list);
const first: Shape = shape();
first.left = 7;
first.tags.push("b");
console.log(shape() === first, shape().left, shape().tags);
console.log(widest([first, { left: 9, tags: [] }]), widest([{ left: 2.5, tags: [] }], { round: Math.floor }), standard.inch * 2);
