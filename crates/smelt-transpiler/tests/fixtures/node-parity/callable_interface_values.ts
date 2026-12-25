// An interface that declares a call signature: a function as it stands, or an object
// that is called.
interface Call { (x: number): number; readonly name: string }
interface Tagged { (x: number): number; tag: string }
interface Plain { (x: string): string }
const f = function named(x: number): number { return x; };
const c: Call = f; const none: Call | null = null as Call | null;
console.log(c == f, c === f, none == undefined, c.name, c(3));
const other = (x: number): number => x + 1;
const d: Call = other; console.log(c == d, c === other, d === other, d.name, d(3));
const t: Tagged = Object.assign((x: number) => x * 2, { tag: "t" }); console.log(t(4), t.tag);
const p: Plain = (x) => x + "!"; console.log(p("a"));
function use(call: Call, x: number): string { return call.name + call(x); }
console.log(use(f, 5), use(c, 6), [1, 2].map(c), [c, d].map((g) => g(1)));
const held: { call: Call } = { call: f }; console.log(held.call(7), held.call.name, held.call === f, held.call === c);
const back: (x: number) => number = c; console.log(back(8), back === f, typeof c, c.length);
const tagged2: Tagged = t; console.log(t === tagged2, tagged2(6)); t.tag = "changed"; console.log(tagged2.tag, tagged2 === t);
interface Chain { (x: number): Chain }
const chain: Chain = (x) => { console.log("chain", x); return chain; }; chain(1)(2);
interface Gen<T> { (x: T): T[]; readonly length: number }
const gen: Gen<string> = (x) => [x]; console.log(gen("g"), gen.length);
