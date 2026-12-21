const opt = function (a?: number, b?: number, c = 1, d?: number): number { return (a ?? 0) + (b ?? 0) + c + (d ?? 0); };
console.log(opt(), opt(1, 2, 3, 4), opt(1));
const held = opt;
console.log(held(), held(5));
const arr = (a?: number, b?: number, c = 1, d?: number): number => (a ?? 0) + (b ?? 0) + c + (d ?? 0);
const arrHeld = arr;
console.log(arr(), arr(1, 2, 3, 4), arrHeld(1));
class M {
  m(a?: number, b?: number, c = 1, d?: number): number { return (a ?? 0) + (b ?? 0) + c + (d ?? 0); }
  static s(a?: number, b?: number, c = 1, d?: number): number { return (a ?? 0) + (b ?? 0) + c + (d ?? 0); }
}
const m = new M();
const bound = m.m.bind(m);
console.log(m.m(), m.m(1, 2, 3, 4), m.m(1), M.s(), M.s(1), bound(), bound(2));
class C {
  total: number;
  constructor(a?: number, b?: number, c = 1, d?: number) { this.total = (a ?? 0) + (b ?? 0) + c + (d ?? 0); }
}
console.log(new C().total, new C(1, 2, 3, 4).total, new C(1).total);
const obj = { f: function (a?: number, c = 1): number { return (a ?? 0) + c; }, g(a?: number, c = 1): number { return (a ?? 0) + c; } };
console.log(obj.f(), obj.f(2), obj.f(2, 5), obj.g(), obj.g(2));
const typed: (a?: number, c?: number) => number = function (a?: number, c = 1): number { return (a ?? 0) + c; };
console.log(typed(), typed(2), typed(2, 7));
const str = function (s = "x", n?: number): string { return s + (n ?? "-"); };
console.log(str(), str("y"), str("y", 3));
const nul = function (v: number | null = 4): string { return String(v); };
console.log(nul(), nul(null), nul(1));
const named = function fact(n: number, acc = 1): number { return n <= 1 ? acc : fact(n - 1, acc * n); };
console.log(named(5), named(3, 2));
const late = function (a = 2, b = a * 3): number { return a + b; };
console.log(late(), late(1), late(1, 1));
const base = 10;
const cap = function (a?: number, b = base + 1): number { return (a ?? 0) + b; };
console.log(cap(), cap(1), cap(1, 2));
const zero: (c?: number) => number = function (c = 0): number { return c + 1; };
const zeroArrow: (c?: number) => number = (c = 0) => c + 1;
console.log(zero(), zero(4), zeroArrow(), zeroArrow(4));
const mapped = [1, 2, 3].map(function (x: number, i = 7): number { return x * 10 + i; });
console.log(mapped.join(","));
const asyncFe = async function (a?: number, c = 2): Promise<number> { return (a ?? 0) + c; };
console.log(await asyncFe(), await asyncFe(1), await asyncFe(1, 1));
const gen = function* (n?: number, step = 2): Generator<number> { for (let i = 0; i < (n ?? 3); i++) yield i * step; };
console.log([...gen()].join(","), [...gen(2)].join(","), [...gen(2, 5)].join(","));
const plain = function (a: number, b: number): number { return a + b; };
console.log(plain(1, 2));
const untyped = function (s = "q"): string { return s.toUpperCase(); };
console.log(untyped(), untyped("w"));
const passUndef = function (c = 9): number { return c; };
console.log(passUndef(undefined), passUndef(0));
const fnList: Array<(x?: number) => number> = [function (x = 3): number { return x * 2; }];
console.log(fnList[0](), fnList[0](5));
