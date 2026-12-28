// The same read as part of an operation on the object, a union, an update or a method.
type Pair = { a: number; b: number };
interface Wide { a: number | string }
interface Other { a: number; kind: string }
function spoil(o: Wide): void { o.a = "s"; }
function kindOf(error: unknown): string { return error instanceof TypeError ? "TypeError" : "other"; }
function bad(): Pair { const p: Pair = { a: 1, b: 2 }; spoil(p); return p; }

// The record's own keys.
function own(p: Pair, key: "a" | "b"): string { try { return `${p[key]}`; } catch (e) { return kindOf(e); } }
// Whole-object operations.
function copied(p: Pair): string { try { const q: Pair = { ...p }; return `${q.b} ${q.a}`; } catch (e) { return kindOf(e); } }
function rested(p: Pair): string { try { const { b, ...rest } = p; return `${b} ${rest.a}`; } catch (e) { return kindOf(e); } }
function cloned(p: Pair): string { try { return `${structuredClone(p).a * 1}`; } catch (e) { return kindOf(e); } }
function shown(p: Pair): string { try { return JSON.stringify(p); } catch (e) { return kindOf(e); } }
// A union of records, an update, a compound assignment, a conditional, a default.
function either(p: Pair | Other): string { try { return `${p.a}`; } catch (e) { return kindOf(e); } }
function bumped(p: Pair): string { try { p.a += 1; return `${p.b}`; } catch (e) { return kindOf(e); } }
function stepped(p: Pair): string { try { p.a++; return `${p.b}`; } catch (e) { return kindOf(e); } }
function picked(p: Pair, on: boolean): string { try { const n = on ? p.a : p.b; return `${n * 1}`; } catch (e) { return kindOf(e); } }
function both(p: Pair): string { try { return `${p.b > 5 && p.a > 0}`; } catch (e) { return kindOf(e); } }
function indexed(p: Pair): string { const xs = [7, 8]; try { return `${xs[p.a]}`; } catch (e) { return kindOf(e); } }
function literal(p: Pair): string { try { const xs = [p.a]; const o = { n: p.a }; return `${xs.length} ${o.n}`; } catch (e) { return kindOf(e); } }
function thrown(p: Pair): string { try { throw p.a * 1; } catch (e) { return typeof e === "number" ? "number" : kindOf(e); } }
class Base { a: number = 1; read(): string { try { return `${this.a * 1}`; } catch (e) { return kindOf(e); } } }
class Sub extends Base { again(): string { try { return `${this.a + 1}`; } catch (e) { return kindOf(e); } } }

for (const make of [(): Pair => ({ a: 1, b: 2 }), bad]) {
  console.log(own(make(), "a"), own(make(), "b"));
  console.log(copied(make()), rested(make()), cloned(make()), shown(make()));
  console.log(either(make()), bumped(make()), stepped(make()), picked(make(), true), picked(make(), false), both(make()));
  console.log(indexed(make()), literal(make()), thrown(make()));
}
const sub = new Sub();
console.log(sub.read(), sub.again());
spoil(sub);
console.log(sub.read(), sub.again());
