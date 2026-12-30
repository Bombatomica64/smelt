// `yield*` of an untyped value: what it steps, is sent, closes and returns.
function* inner(): Generator<number, string, any> {
  try { const got = yield 1; console.log("got", got); yield 2; } catch (e) { console.log("caught", (e as Error).message); yield 9; } finally { console.log("inner fin"); }
  return "end";
}
function* outer(v: any): Generator<any, any, any> {
  try { const r = yield* v; console.log("value", r); return r; } finally { console.log("outer fin"); }
}
function* numbers(v: any): Generator<number> { yield* v; }
const show = (s: IteratorResult<any, any>) => console.log(s.done, s.value);
const a = outer(inner()); show(a.next("lost")); show(a.next("sent")); show(a.next()); show(a.next());
const b = outer(inner()); show(b.next()); show(b.return("early")); show(b.next());
const c = outer(inner()); show(c.next()); show(c.throw(new Error("in"))); show(c.next());
for (const x of outer([1, "b"])) console.log(x);
for (const x of outer("h\u{1f600}")) console.log(x);
for (const x of outer(new Map([["k", 1]]))) console.log(x[0], x[1]);
for (const x of outer(new Set([1, 2]))) { console.log(x); break; }
let sum = 0; for (const n of numbers([1, 2, 3])) sum += n; console.log(sum);
const l = outer([1, 2]); show(l.next()); show(l.return("list"));
const bare: any = { [Symbol.iterator]() { let i = 0; return { next(v: any) { console.log("next", v); return { value: i++, done: i > 2 }; } }; } };
const d = outer(bare); show(d.next("x")); show(d.next("y")); show(d.next("z"));
const e = outer(bare); show(e.next()); show(e.return("none"));
const f = outer(bare); f.next(); try { f.throw(new Error("lost")); } catch (x) { console.log(x instanceof TypeError, (x as Error).message); }
const closes: any = { [Symbol.iterator]() { return { next() { return { value: 1, done: false }; }, return(v: any) { console.log("closing", v); return { value: "R" + v, done: true }; } }; } };
const g = outer(closes); g.next(); show(g.return("v"));
const h = outer(closes); h.next(); try { h.throw(new Error("lost")); } catch (x) { console.log(x instanceof TypeError); }
for (const bad of [null, undefined, 5, {}] as any[]) { try { outer(bad).next(); console.log("none"); } catch (x) { console.log(x instanceof TypeError); } }
function* guarded(v: any): Generator<any> { try { yield* v; } catch (x) { yield "guard " + (x as Error).name; } }
console.log([...guarded(null)].join(), [...guarded([1])].join());
const j = outer([1, 2]); j.next(); try { j.throw(new Error("lost")); } catch (x) { console.log(x instanceof TypeError); }
