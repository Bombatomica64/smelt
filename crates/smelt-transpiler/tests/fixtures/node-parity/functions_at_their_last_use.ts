// A function value handed on for the last time, by each way there is, and again where it is used after.
type Step = (n: number) => number;
interface Tool { name: string; run: Step; other?: Step }

function returned(by: number): Step { const add: Step = (n) => n + by; return add; }
function listed(step: Step): Step[] { return [step]; }
function twice(step: Step): Step[] { return [step, step]; }
function kept(step: Step): Tool { return { name: "kept", run: step }; }
function both(step: Step): Tool { return { name: "both", run: step, other: step }; }
function pushed(all: Step[], step: Step): Step { all.push(step); return step; }
function chosen(first: Step | undefined, second: Step): Step { return first ?? second; }
function branched(is: boolean, first: Step, second: Step): Step { let out = first; if (is) out = second; return out; }
function erased(step: Step): unknown { return step; }
function wrapped(step: Step): Step { return (n) => step(step(n)); }
function widened(step: Step): (n: number, extra: string) => number { return step; }
function optional(step?: Step): number { return step === undefined ? -1 : step(1); }
function mapped(items: number[], step: Step): number[] { return items.map(step); }
function looped(step: Step, times: number): Step[] {
  const all: Step[] = [];
  for (let i = 0; i < times; i++) all.push(step);
  return all;
}

const three = returned(3);
const double: Step = (n) => n * 2;
console.log(three(1), listed(three)[0]!(2), twice(three).map((step) => step(3)), mapped([1, 2], three));
const tool = both(double);
console.log(tool.run(4), tool.other?.(5), tool.run === tool.other, kept(double).run === double);
const all: Step[] = [];
console.log(pushed(all, three) === three, all.length, all[0] === three, all[0]!(7));
console.log(chosen(undefined, three) === three, chosen(double, three) === double);
console.log(branched(true, three, double) === double, branched(false, three, double) === three);
console.log(erased(three) === three, typeof erased(double), (erased(double) as Step)(8));
console.log(wrapped(three)(1), widened(double)(9, "x"), optional(), optional(three));
const many = looped(double, 3);
console.log(many.length, new Set(many).size, many.every((step) => step === double));

// Texts compared where they are, in a variable, a field, an element and a closure.
interface Row { country: string; tags: string[] }
const rows: Row[] = [{ country: "it", tags: ["a"] }, { country: "fr", tags: ["b", "b"] }];
function find(country: string): Row | undefined { return rows.find((row) => row.country === country); }
function same(left: Row, right: Row): boolean { return left.country === right.country; }
function repeats(row: Row): boolean { return row.tags[0] === row.tags[1]; }
console.log(find("fr")?.tags, find("de"), same(rows[0]!, rows[1]!), same(rows[0]!, rows[0]!), rows.map(repeats));
console.log(rows[0]!.country !== rows[1]!.country, rows[0]!.country == "it");
