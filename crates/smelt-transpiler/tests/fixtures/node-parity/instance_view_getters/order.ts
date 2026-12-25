// When and how often a getter behind an interface runs, and what its throw reaches.
interface Risky { value: number; ok: boolean }
class Trap { ok = true; runs = 0; get value(): number { this.runs++; if (!this.ok) throw new Error("no value"); return this.runs; } }
const trap = new Trap();
const risky: Risky = trap;
function bump(): number { risky.ok = !risky.ok; return 10; }
function order(r: Risky): string { const total = r.value + bump() * 0; bump(); return `${total} ${trap.runs}`; }
console.log(order(risky));
function twice(r: Risky): number { return r.value + r.value * 100; }
console.log(twice(risky));
function drop(r: Risky): void { r.value; void r.value; }
drop(risky); console.log(trap.runs);
function local(r: Risky): string { try { const v = r.value; return "got " + v; } catch (error) { return (error as Error).message; } finally { console.log("finally"); } }
console.log(local(risky)); risky.ok = false; console.log(local(risky));
function branch(r: Risky): string { try { if (r.value > 3) return "big"; return "small"; } catch { return "thrown"; } }
console.log(branch(risky)); risky.ok = true; const before = trap.runs; console.log(branch(risky), trap.runs - before);
function store(r: Risky, into: { kept: number }): string { try { into.kept = r.value; return "kept"; } catch { return "lost"; } }
const box = { kept: 0 }; const start = trap.runs; console.log(store(risky, box), box.kept - start, trap.runs - start);
risky.ok = false; console.log(store(risky, box), box.kept - start);
risky.ok = true;
interface Temp { celsius: number; f: number }
class Fixed { celsius = 1; get f() { return 7; } }
class Strict { celsius = 1; get f() { return this.celsius; } set f(v: number) { if (v < 0) throw new RangeError("too cold " + v); this.celsius = v; } }
function set(t: Temp, v: number): string { try { t.f = v; return "set " + t.f; } catch (error) { return (error as Error).name + " " + (error as Error).message; } }
console.log(set(new Fixed(), 3)); console.log(set(new Strict(), 4)); console.log(set(new Strict(), -4));
function add(t: Temp): string { try { t.f -= 9; t.f++; return "done"; } catch (error) { return (error as Error).message; } }
console.log(add(new Strict()), add(new Fixed()));
const list: Risky[] = [trap, { value: 5, ok: true }];
let sum = 0; for (const r of list) { if (r.ok) sum += r.value > 0 ? 1 : 0; } console.log(sum);
interface Growing { size: number; add(): void; all: Growing[] }
class Pool { all: Growing[] = []; get size(): number { if (this.all.length < 3) this.all.push(this); return this.all.length; } add(): void { this.all.push(this); } }
const pool = new Pool(); const growing: Growing = pool; pool.add();
let seen = 0; for (const g of growing.all) seen += g.size; console.log(seen, pool.all.length);
const { value } = risky; const again = risky.value; console.log(again - value);
export {};
