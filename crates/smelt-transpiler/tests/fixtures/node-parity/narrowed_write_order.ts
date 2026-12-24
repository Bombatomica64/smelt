// The object and the key of a compound write are evaluated once, before the value.
interface Wide { v: number | string }
const log: string[] = [];
function obj(o: Wide): Wide { log.push("obj"); return o; }
function at(i: number): number { log.push("key" + i); return i; }
function val(n: number): number { log.push("val" + n); return n; }
let o: Wide = { v: 3 };
const first = o;
if (typeof o.v === "number") { o.v += val(2); }
console.log(o.v, log.join());
log.length = 0;
const list: (number | string)[] = [1, "a", 5];
let i = 0;
if (typeof list[i] === "number") { list[i] = (list[i] as number) + 1; }
const seen = obj(o);
if (typeof seen.v === "number") { obj(seen).v += "s" + val(4); }
console.log(o.v, log.join());
log.length = 0;
list[at(1)] += "z";
console.log(list.join(), log.join());
function swap(b: Wide): number {
  if (typeof b.v !== "number") { return -1; }
  const held = b;
  b.v += (b = { v: 100 }, 1);
  return held.v as number;
}
console.log(swap({ v: 7 }));
function step(b: Wide): string { if (typeof b.v === "number") { const was = b.v++; return was + ":" + b.v; } return "text"; }
console.log(step({ v: 4 }), step({ v: "x" }));
console.log(first === o);
let k = 0;
const nums: Record<string, number | string> = { a0: 1, a1: 2 };
const key = (): string => "a" + k++;
nums[key()] += "!";
console.log(JSON.stringify(nums), k);
