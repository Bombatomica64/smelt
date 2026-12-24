interface One { n: number; s: string; k?: One }
interface Two { n: number }
class Counter {
  n = 1;
  set(value: number): number { this.n = 5; return value; }
}
interface Box<T> { held: T; label: string }

const one = (): One => ({ n: 1, s: 'a' });

// The closure called stores through another name of the object.
function closures(v: One, w: One): void {
  const f = (a: number): number => { v.n += 4; return a; };
  console.log(f(w.n), v.n);
  console.log(w.n + f(w.n) + w.n);
  w.n = f(w.n) + w.n;
  console.log(v.n);
  const g = (a: number, b: string): string => { v.n = 7; v.s = 'z'; return a + b; };
  console.log(g(w.n, w.s), v.s);
  const h = (a: string): string => { v.s += 'y'; return a; };
  console.log(`${w.s}${h(w.s)}${w.s}`);
}

// So does a function that is given it.
function store(o: One, a: number): number { o.n = a + 10; return a; }
function deep(o: One, a: number): number { return store(o, a + 1); }

const shared = one();
const alias = shared;
function storeShared(a: number): number { shared.n = 5; return a; }

function functions(): void {
  const v = one();
  const w = v;
  console.log(store(v, w.n), v.n, deep(v, w.n), w.n);
  console.log(storeShared(alias.n), shared.n);
}

// The object is found in a list, or in another object.
function found(): void {
  const v = one();
  const list = [v];
  const outer: One = { n: 2, s: 'o', k: v };
  const f = (a: number): number => { v.n += 5; return a; };
  console.log(f(list[0]!.n), v.n, f(outer.k!.n), v.n);
}

// The other name is wider.
function wider(): void {
  const v = one();
  const w: Two = v;
  const f = (a: number): number => { v.n = 5; return a; };
  console.log(f(w.n), w.n);
}

// The statement stores one field and reads another name of the object.
function fields(): void {
  const v = one();
  const w = v;
  w.n = v.n;
  v.n = w.n + 1;
  w.n += v.n;
  console.log(w.n, v.n);
}

function classes(): void {
  const v = new Counter();
  const w = v;
  const f = (a: number): number => { v.n = 9; return a; };
  console.log(f(w.n), v.set(w.n), v.set(v.n), w.n);
}

function generic(): void {
  const v: Box<string> = { held: 'x', label: 'l' };
  const w = v;
  const put = (value: string): string => { v.held += value; return value; };
  console.log(put(w.held), put(w.label), w.held);
}

// The method called on a field stores into the object that holds it.
let hook: () => void = () => {};
class Part {
  n: number;
  constructor(n: number) { this.n = n; }
  toString(): string { hook(); return 'p' + this.n; }
  add(by: number): number { hook(); this.n += by; return this.n; }
}
interface Whole { part: Part; count: number }
class Owner {
  count = 0;
  part = new Part(1);
  text(): string { return `${this.part}` + String(this.part); }
}

function receivers(): void {
  const w: Whole = { part: new Part(1), count: 0 };
  const first = w.part;
  hook = () => { w.count += 1; w.part = new Part(w.part.n + 10); };
  console.log(String(w.part), `<${w.part}>`, '' + w.part, w.count);
  console.log(w.part.add(w.part.n), w.part.n, w.part.toString().length + w.count, first.n);
  const owner = new Owner();
  hook = () => { owner.count += 1; owner.part = new Part(owner.count + 1); };
  console.log(owner.text(), owner.count);
}

// Different objects of one type stay apart.
function apart(): void {
  const v = one();
  const w = one();
  console.log(store(v, w.n), v.n, w.n);
}

const both = one();
closures(both, both);
closures(one(), one());
functions();
found();
wider();
fields();
classes();
generic();
receivers();
apart();
