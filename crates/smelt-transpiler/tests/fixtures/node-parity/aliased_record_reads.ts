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

function put<T>(box: Box<T>, value: T): T { const old = box.held; box.held = value; return old; }

function generic(): void {
  const v: Box<string> = { held: 'x', label: 'l' };
  const w = v;
  console.log(put(v, w.held + '!'), put(v, w.label), w.held);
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
apart();
