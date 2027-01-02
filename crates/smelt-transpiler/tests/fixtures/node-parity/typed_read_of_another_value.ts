// A property read at its own type while the object holds a value of another one: arithmetic
// converts it, a place for a number refuses it.
interface Num { v: number }
interface Wide { v: number | string }
class Pt { v: number; constructor(v: number) { this.v = v; } twice(): number { return this.v * 2; } own(): number { return this.v; } }
function rename(o: Wide): void { o.v = "s"; }
function next(o: Num): number { return o.v + 1; }

const n: Num = { v: 1 };
rename(n);
const wide: Wide = n;
console.log(wide.v);
try { console.log(next(n)); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
n.v = 2;
console.log(next(n), wide.v);

const pt = new Pt(1);
rename(pt);
try { console.log(pt.twice()); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
try { console.log(pt.own()); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
pt.v = 2;
console.log(pt.twice());

// The same record, written through its own type at wider type arguments.
interface Slot<T> { held: T; test(value: T): string; }
const slot: Slot<number> = { held: 1, test: (value) => `n${value}` };
const slots: Slot<number | string>[] = [];
slots.push(slot);
slots[0].held = "s";
try { console.log(slot.held + 1); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
try { console.log(slot.test(slot.held)); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
slots[0].held = 6;
console.log(slot.held + 1, slot.test(3));
