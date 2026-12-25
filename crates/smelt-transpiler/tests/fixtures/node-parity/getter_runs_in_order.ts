// A property read behind an interface, a union or a bound runs its getter once, and
// getters run in the order of the source, whichever type each is read through.
interface Gauge { value: number; label: string; count: number }
let runs = 0;
let level = 0;
class Meter implements Gauge {
  count = 0;
  #left: number;
  constructor(start: number) { this.#left = start; }
  get value(): number { runs++; this.count++; return this.#left--; }
  get label(): string { runs++; return this.#left > 0 ? "on" : ""; }
}
class Other { count = 1; get value(): number { runs++; return 0; } get label(): string { runs++; return "other"; } }
const show = (label: string, value: unknown): void => { console.log(label, value, runs); runs = 0; };

const literal: Gauge = { count: 0, get value() { runs++; return level++; }, get label() { runs++; return level > 1 ? "high" : ""; } };
const gauge: Gauge = new Meter(2);
for (const each of [literal, gauge]) {
  show("if", each.value ? "yes" : "no");
  show("or", each.value || 100);
  show("or", each.value || 100);
  show("text", each.label || "empty");
  show("typeof", typeof each.value);
}
const read = (either: Meter | Other): number => either.value || 100;
show("union", [read(new Other()), read(new Meter(3))].join());
const bound = <T extends Gauge>(value: T): number => value.value || 100;
show("bound", [bound(new Meter(0)), bound(new Meter(4))].join());
const guarded = (value: Meter): number => { try { return value.value || 100; } catch { return -1; } };
show("guarded", [guarded(new Meter(0)), guarded(new Meter(5))].join());
const guardedBound = <T extends Gauge>(value: T): number => { try { return value.value || 100; } catch { return -1; } };
show("guarded bound", [guardedBound(new Meter(0)), guardedBound(new Meter(5))].join());
const maybe = (value: Gauge | undefined): number => value?.value || 100;
show("maybe", [maybe(undefined), maybe(new Meter(0)), maybe(new Meter(6))].join());

const own = new Meter(9);
const seen: Gauge = own;
console.log(seen.value, seen.value, own.value, seen.value);
console.log(own.value, seen.value, own.value);
console.log([seen.value, own.value], `${seen.value} ${own.value}`, seen.value - own.value);
console.log(own.count, own.value, own.count, seen.value, own.count);
const { value, label } = seen;
console.log(value, label, own.count);
export {};
