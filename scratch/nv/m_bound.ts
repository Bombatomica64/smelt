// A getter that throws inside a `try`: behind an interface, of an untyped record, and of an erased value.
interface Runner { run: (by: number) => number; rows: unknown }
let count = 0;
class Fast { get run(): (by: number) => number { count += 1; if (count > 2) throw new Error("tired"); return (by) => by * 2; } get rows(): unknown { return [1, 2, 3]; } }
const runner: Runner = new Fast();
for (let i = 0; i < 4; i++) {
  try { console.log(runner.run(i)); } catch (e) { console.log("caught", String(e)); }
}
const bag: Record<string, unknown> = { get list(): number[] { return [3, 1, 2]; }, get bad(): number { throw new Error("bad"); }, twice: (n: number) => n * 2 };
try { console.log((bag.list as number[]).map((n) => n + 1).length); } catch (e) { console.log("caught", String(e)); }
try { const v = bag.bad; console.log(v); } catch (e) { console.log("caught", String(e)); }
try { console.log((bag.twice as (n: number) => number)(4)); } catch (e) { console.log("caught", String(e)); }
const any: any = bag;
try { console.log(any.list.map((n: number) => n * 3)); console.log(any.bad); } catch (e) { console.log("caught", String(e)); }
console.log(count);

// A getter that answers a function, beside a method and an optional one.
interface Steps { step: (by: number) => number; undo(): number; log?: (text: string) => void }
class Walk {
  at = 0;
  get step(): (by: number) => number { const from = this.at; return (by) => { this.at = from + by; return this.at; }; }
  undo(): number { this.at -= 1; return this.at; }
  get log(): ((text: string) => void) | undefined { return this.at > 3 ? (text) => { console.log(text, this.at); } : undefined; }
}
const walk = new Walk();
const steps: Steps = walk;
console.log(steps.step(2), steps.undo(), walk.at, steps.log);
const step = steps.step;
walk.at = 10;
console.log(step(5), steps.step(5), typeof steps.step);
steps.log?.("far");
export {};
