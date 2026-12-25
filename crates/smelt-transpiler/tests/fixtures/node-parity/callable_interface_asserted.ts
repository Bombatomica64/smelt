// A function asserted to a callable interface with required members, which the program assigns afterwards.
interface Chain { (x: number): Chain; value: number }
function chain(start: number): Chain {
  const c = ((x: number) => chain(start + x)) as Chain;
  c.value = start;
  return c;
}
console.log(chain(1)(2)(3).value, chain(4).value);
interface Tag { (x: number): number; tag: string; count?: number }
function build(t: string): Tag { const f = ((x: number) => x + f.tag.length) as Tag; f.tag = t; f.count = 0; f.count += 2; return f; }
const b = build("abc"); console.log(b(1), b.tag, b.count); b.tag = "z"; console.log(b(1), b.tag);
function twice(t: string): Tag { const f = function (x: number): number { return x * 2; } as Tag; f.tag = t; return f; }
let g: Tag = ((x: number) => x - 1) as Tag; g.tag = "outer"; const h = g; h.tag = "shared";
console.log(twice("q").tag, twice("q")(4), g.tag, g(1));
function plain(x: number): number { return x + 100; }
const p = plain as Tag; p.tag = "pl"; console.log(p.tag, p(1));
const through = { make: (t: string): Tag => { const f = ((x: number) => x) as unknown as Tag; f.tag = t; return f; } }; console.log(through.make("m").tag);
interface Cb<T> { (x: T): T; last: T; run(x: T): T }
function wrap<T>(init: T): Cb<T> { const c = ((x: T) => { c.last = x; return x; }) as Cb<T>; c.last = init; c.run = (x) => c(x); return c; }
const w = wrap("i"); console.log(w.last, w("n"), w.last, w.run("r"), w.last);
interface Over { (x: number): number; (x: string): string; tag: string; list: number[] }
const o = ((x: any) => x) as Over; o.tag = "o"; o.list = [1]; o.list.push(2); console.log(o(4), o("s"), o.tag, o.list.length);
const maybe: Tag | undefined = ((x: number) => x) as Tag; maybe.tag = "opt"; console.log(maybe?.tag);
function hof(f: (x: number) => number): Tag { const t = f as Tag; t.tag = "hof"; return t; } console.log(hof((x) => x * 3)(3), hof((x) => x).tag);
