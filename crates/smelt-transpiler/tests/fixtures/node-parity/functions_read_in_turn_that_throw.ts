// A function read before its arguments may throw like one called in place.
class Tasks {
  run: (n: number) => number = (n) => { if (n > 0) throw new RangeError("run " + n); return n; };
  swaps = 0;
  swap(): number { this.swaps++; this.run = (n) => n + 100; return 1; }
  reset(): void { this.run = (n) => { if (n > 0) throw new RangeError("run " + n); return n; }; }
  call(): number { return this.run(this.swap()); }
  guarded(): string { try { return "got " + this.run(this.swap()); } catch (e) { return e instanceof RangeError ? "range " + e.message : "other"; } }
  cleanup(): string { let out = ""; try { out += this.run(this.swap()); } catch (e) { out += (e as Error).message; } finally { out += " finally"; } return out; }
}
const tasks = new Tasks();
console.log(tasks.guarded()); tasks.reset();
console.log(tasks.cleanup()); tasks.reset();
try { console.log(tasks.call()); } catch (e) { console.log("outer", (e as Error).name, (e as Error).message); }
console.log(tasks.run(1), tasks.swaps); tasks.reset();
function caller(t: Tasks): number { return t.run(t.swap()) + 1; }
function middle(t: Tasks): number { return caller(t) * 2; }
try { middle(tasks); } catch (e) { console.log((e as Error).message); } tasks.reset();
interface Holder { f: (xs: number[]) => number; n: number }
const holder: Holder = { f: (xs) => { if (xs.length > 1) throw new TypeError("long"); return xs.length; }, n: 0 };
function items(): number[] { holder.f = () => 7; return [1, 2]; }
function tried(): string { try { holder.f(items()); return "no"; } catch (e) { return (e as Error).name + (e as Error).message; } }
console.log(tried(), holder.f([1, 2]));
// passed on and thrown by the one it was passed to
function apply(f: (n: number) => number, n: number): number { return f(n); }
function passed(): string { try { return "got" + apply(tasks.run, tasks.swap()); } catch (e) { return "caught " + (e as Error).message; } }
console.log(passed(), tasks.run(5)); tasks.reset();
// async
interface Job { go: (n: number) => Promise<number> }
const job: Job = { go: async (n) => { if (n > 0) throw new Error("job " + n); return n; } };
function swapJob(): number { job.go = async (n) => n + 50; return 2; }
async function main(): Promise<void> {
  try { console.log(await job.go(swapJob())); } catch (e) { console.log("async", (e as Error).message); }
  console.log(await job.go(1));
}
await main();
