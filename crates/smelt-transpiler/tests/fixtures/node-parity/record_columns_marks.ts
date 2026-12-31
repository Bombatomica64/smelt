// One loop only: the mark asks for columns where the count of loops does not.
/** @columns */
interface Step { at: number; cost: number; label: string; next: number; }
/** @rows */
interface Edge { from: number; to: number; cost: number; label: string; }
/**
 * A record that is handed on whole.
 * @columns
 */
export interface Whole { a: number; b: number; c: number; }
function show(one: Whole): void { console.log(one.a + one.b); }
const steps: Step[] = [];
const edges: Edge[] = [];
const wholes: Whole[] = [];
for (let i = 0; i < 4; i++) {
  steps.push({ at: i, cost: i * 2, label: `s${i}`, next: i + 1 });
  edges.push({ from: i, to: i + 1, cost: i / 2, label: `e${i}` });
  wholes.push({ a: i, b: i, c: i });
}
let cost = 0;
for (const one of steps) cost += one.cost;
for (const one of edges) cost += one.cost;
for (const one of edges) cost += one.to;
for (const one of wholes) show(one);
console.log(cost, steps.length);
