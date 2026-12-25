// Assigning to a pattern: defaults, a rest, nesting and objects.
let a = 0, b = 0, c = 0, label = "";
let rest: number[] = [];
const log: string[] = [];
function say(at: string, value: number): number { log.push(at); return value; }
const xs: number[] = [1];
[a, b = say("b", 7)] = xs; console.log(a, b, log.join());
[a = say("a", 5), ...rest] = [3, 4, 5]; console.log(a, rest, log.join());
[a, b] = [b, a]; console.log(a, b);
[a, b = a] = [9]; console.log(a, b);
const o: { a?: number; label: string; deep: { c?: number } } = { label: "n", deep: {} };
({ a, label, deep: { c = 6 } } = { ...o, a: 2 }); console.log(a, label, c);
({ a = 8, label = "none" } = o); console.log(a, label);
const box = { x: 0, y: 0 }; const cells = [0, 0, 0];
({ a: box.x = 4, label: label } = o); [box.y, cells[1]] = [5, 6]; console.log(box, cells, label);
let i = 0; [i, cells[i]] = [2, 9]; console.log(i, cells);
let others: { label: string; deep: { c?: number } };
({ a = 1, ...others } = o); console.log(a, others);
let n: number | null = 1; ({ n = 3 } = { n: null } as { n?: number | null }); console.log(n);
[n = 3] = [null] as (number | null)[]; console.log(n);
[n = 3] = [] as (number | null)[]; console.log(n);
const key = "label"; ({ [key]: label } = { label: "computed" }); console.log(label);
export {};
