// Reads that take any value, in every kind of block a `try` is made of: what a wider view stored is read.
interface Point { x: number; tag: string }
interface Wide { x: number | string; tag: string }
function widen(o: Wide): void { o.x = "s"; }
function kindOf(error: unknown): string { return error instanceof TypeError ? "TypeError" : "other"; }
function fresh(): Point { const made: Point = { x: 1, tag: "p" }; widen(made); return made; }
function returned(p: Point): number | string { try { return p.x; } catch (e) { return kindOf(e); } }
function logged(p: Point): void { try { console.log("read", p.x); } catch (e) { console.log("logged", kindOf(e)); } }
function captured(p: Point): string { const read = (): string => { try { return `${p.x}`; } catch (e) { return kindOf(e); } }; return read(); }
function finished(p: Point): string { try { return `${p.x}`; } catch (e) { return kindOf(e); } finally { console.log("finally"); } }
function passed(p: Point): string {
  try { try { return `${p.x}`; } finally { console.log("inner"); } } catch (e) { return `outer ${kindOf(e)}`; }
}
function* each(p: Point): Generator<string> { try { yield `${p.x}`; } catch (e) { yield kindOf(e); } }
async function later(p: Point): Promise<string> { try { await Promise.resolve(); return `${p.x}`; } catch (e) { return kindOf(e); } }
function picked(p: Point, on: boolean): string { try { const n = on ? p.x : p.tag; return `${n}`; } catch (e) { return kindOf(e); } }
function thrown(p: Point): string { try { throw p.x; } catch (e) { return typeof e === "number" ? "number" : kindOf(e); } }
function nested(row: { at: Point }): string { try { return `${row.at.x}`; } catch (e) { return kindOf(e); } }
function cloned(p: Point): string { try { return `${structuredClone(p).x}`; } catch (e) { return kindOf(e); } }
class Base { x: number = 1; tag: string = "b"; read(): string { try { return `${this.x}`; } catch (e) { return kindOf(e); } } }
class Sub extends Base { again(): string { try { return String(this.x); } catch (e) { return kindOf(e); } } }
for (const make of [(): Point => ({ x: 3, tag: "plain" }), fresh]) {
  console.log(returned(make()), captured(make()), finished(make()), passed(make()), [...each(make())].join());
  logged(make());
  console.log(nested({ at: make() }), cloned(make()));
  console.log(picked(make(), true), picked(make(), false), thrown(make()));
}
const sub = new Sub();
console.log(sub.read(), sub.again());
widen(sub);
console.log(sub.read(), sub.again());
later(fresh()).then((text) => console.log("later", text));
