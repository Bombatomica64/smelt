// A getter behind an interface, or of a class, runs only on the path that reads it:
// not ahead of the branch, and once for each turn of a loop.
interface Gauge { value: number; next: Gauge | undefined; items: number[]; run: (by: number) => number }
const log: string[] = [];
class Meter implements Gauge {
  #name: string;
  #left: number;
  constructor(name: string, left: number) { this.#name = name; this.#left = left; }
  get value(): number { log.push(this.#name); return this.#left--; }
  get next(): Gauge | undefined { log.push(`${this.#name}.next`); return this.#left > 0 ? this : undefined; }
  get items(): number[] { log.push(`${this.#name}.items`); return [this.#left, 7]; }
  get run(): (by: number) => number { log.push(`${this.#name}.run`); return (by) => by + this.#left; }
}
const show = (label: string, value: unknown): void => {
  console.log(label, value, log.join());
  log.length = 0;
};
const pair = (left: number, right: number): [Gauge, Gauge, Meter] => [new Meter("a", left), new Meter("b", right), new Meter("c", right)];

for (const left of [0, 1]) {
  const [a, b, c] = pair(left, 5);
  show("and", a.value && b.value);
  show("or", a.value || b.value);
  show("class and", left > 0 && c.value > 1);
  show("class or", left > 0 || c.value > 1);
  show("ternary", left ? a.value : b.value);
  show("ternary test", a.value > 0 ? b.value : c.value);
  show("coalesce", (left ? undefined : 3) ?? b.value);
  show("coalesce read", a.next?.value ?? c.value);
  show("chain", left > 0 && b.next !== undefined && b.next.value > 0);
  show("nested", (left && a.value) || (c.value && b.value));
}

const given = (value: number | undefined, gauge: Gauge): number => value ?? gauge.value;
show("argument kept", given(1, new Meter("d", 4)));
show("argument taken", given(undefined, new Meter("d", 4)));
const fallback = (gauge: Gauge, value: number = gauge.value): number => value;
show("default unused", fallback(new Meter("e", 4), 2));
show("default used", fallback(new Meter("e", 4)));

const turns: Gauge = new Meter("w", 3);
let count = 0;
while (turns.value > 0) count++;
show("while", count);
const inner: Gauge = new Meter("f", 2);
for (let i = 0; i < 2 && inner.value > 0; i++) count++;
show("for", count);
const last: Gauge = new Meter("g", 2);
do { count++; } while (count < 100 && last.value > 0);
show("do", count);
while (count > 0 || turns.value > 100) count = 0;
show("while or", count);

let assigned: number | undefined = 5;
assigned ??= turns.value;
show("assign kept", assigned);
assigned = undefined;
assigned ??= turns.value;
show("assign taken", assigned);
let truthy = 1;
truthy ||= turns.value;
truthy &&= inner.value;
show("assign logical", truthy);

const early = (gauge: Gauge, stop: boolean): number => { if (stop) return 0; return gauge.value + gauge.run(gauge.value); };
show("return", early(new Meter("h", 4), true));
show("call", early(new Meter("h", 4), false));
const attempt = (gauge: Gauge, fail: boolean): string => {
  try { if (fail) throw new Error("no"); return `got ${gauge.value || gauge.items[1]}`; } catch { return "failed"; }
};
show("try fail", attempt(new Meter("i", 0), true));
show("try", attempt(new Meter("i", 0), false));
switch (count) { case 1: show("case", turns.value); break; default: show("default", inner.items.length); }
export {};
