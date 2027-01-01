import { deepStrictEqual } from "node:assert";
// A list stored by field beside code that converts, clones and compares other values.
/** @columns */
interface Sample { at: number; value: number; label: string; low: number; high: number; owner: Sensor | null; }
interface Config { name: string; limits: number[]; }
class Sensor {
  readonly samples: Sample[] = [];
  next: Sensor | null = null;
  constructor(readonly name: string) {}
  take(value: number): void {
    this.samples.push({ at: this.samples.length, value, label: this.name, low: value - 1, high: value + 1, owner: null });
  }
  mean(): number {
    let sum = 0;
    for (const one of this.samples) sum += one.value;
    return sum / this.samples.length;
  }
  latest(): number {
    let at = -1;
    for (const one of this.samples) at = Math.max(at, one.at);
    return at;
  }
}
function firstOf<T>(items: T[]): T { return items[0]; }
function show(value: unknown): string { return JSON.stringify(value); }

const config: Config = { name: "c", limits: [1, 2] };
const copy = structuredClone(config);
copy.limits.push(3);
console.log(config, copy, show(config), firstOf([3, 4]));
const parsed = JSON.parse('{"name":"p","limits":[9]}') as Config;
console.log(parsed.limits, parsed.name);
try { deepStrictEqual(config, copy); } catch { console.log("differ"); }
const a = new Sensor("a");
const b = new Sensor("b");
a.next = b; b.next = a;
for (let i = 0; i < 5; i++) { a.take(i * 2); b.take(i / 2); }
console.log(a.mean(), b.mean(), a.latest(), a.next.name);
const sensors = new Map<string, Sensor>([["a", a], ["b", b]]);
for (const [name, sensor] of sensors) console.log(name, sensor.mean());
const byDay: Record<string, Sample[]> = {};
for (let i = 0; i < 4; i++) {
  (byDay[`d${i % 2}`] ??= []).push({ at: i, value: i * i, label: "x", low: 0, high: 1, owner: null });
}
for (const day of Object.keys(byDay)) {
  let top = 0;
  for (const one of byDay[day]) top = Math.max(top, one.value);
  console.log(day, top, byDay[day].length);
}
