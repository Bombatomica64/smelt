// A getter whose answer changes without a write to a shared property, and which shows when it runs.
interface Counted { readonly next: number; label: string }
class Counter { #count = 0; label = "c"; get next() { return ++this.#count; } }
const counter = new Counter();
const counted: Counted = counter;
console.log(counted.next, counted.next, counter.next, counted.next);
interface Sized { size: number; add(k: string): void }
class Bag { #items = new Map<string, number>(); get size() { return this.#items.size; } add(k: string) { this.#items.set(k, 1); } }
const bag = new Bag();
const sized: Sized = bag;
sized.add("a"); bag.add("b");
console.log(sized.size, bag.size);
let level = 1;
interface Leveled { level: number }
class Room { get level() { console.log("asked"); return level; } }
const leveled: Leveled = new Room();
console.log("before");
level = 4;
console.log(leveled.level);
const twice = leveled.level + leveled.level;
console.log(twice);
interface Risky { value: number; ok: boolean }
class Trap { ok = true; get value(): number { if (!this.ok) throw new Error("no value"); return 1; } }
const trap = new Trap();
const risky: Risky = trap;
console.log(risky.value);
risky.ok = false;
try { console.log(risky.value); } catch (error) { console.log((error as Error).message, trap.ok); }
interface Temp { celsius: number; f: number }
class Thermo { celsius = 0; get f() { return this.celsius * 2 + 30; } set f(v: number) { console.log("set", v); this.celsius = (v - 30) / 2; } }
const thermo = new Thermo();
const temp: Temp = thermo;
temp.f = 50; console.log(thermo.celsius, temp.f);
temp.f += 10; console.log(thermo.celsius, temp.celsius);
temp.celsius++; console.log(thermo.f);
class Fixed { celsius = 1; get f() { return 7; } }
const fixed: Temp = new Fixed();
try { fixed.f = 3; } catch (error) { console.log(error instanceof TypeError, (error as Error).message); }
console.log(fixed.f, fixed.celsius);
const temps: Temp[] = [thermo, fixed, { celsius: 5, f: 6 }];
let sum = 0; for (const t of temps) { t.celsius += 1; sum += t.f; }
console.log(sum, thermo.celsius, temps.map((t) => t.celsius).join());
export {};
