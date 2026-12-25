// A class instance held as `any`: its methods and the untyped side write one object.
class Base { rows: number[] = []; n = 0; protected p = 1; #q = 2;
  keep(rows: number[]): number { this.rows = rows; this.rows.push(9); this.n = 5; this.p = 8; this.#q++; return this.#q; } }
class Sub extends Base { tag = "a"; one: { a: number } = { a: 1 };
  override keep(rows: number[]): number { this.tag = "z"; this.one = { a: 7 }; return super.keep(rows) + 100; } }
function show(b: Base): void { console.log(b.keep([1]), b.n); }
class Box<T> { items: T[] = []; last: T | undefined = undefined; put(x: T): void { this.items = [...this.items, x]; this.last = x; } }
class Acc { v = 1; get twice(): number { return this.v * 2; } set twice(n: number) { this.v = n / 2; } bump(): void { this.v++; } }
class Arrow { v = 1; inc = (): number => { this.v++; return this.v; }; w = "w"; }
const s: any = new Sub(); const b: any = new Base();
console.log(s.tag, b.n);
console.log(s.keep([1, 2]), s.rows.length, s.n, s.tag, s.one.a, s.p, Object.keys(s).join());
console.log(b.keep([1]), b.rows.length, b.n, b.p, Object.keys(b).join());
show(s); show(b);
const box: any = new Box<string>(); console.log(box.items.length); box.put("k"); console.log(box.items.length, box.last, JSON.stringify(box));
const acc: any = new Acc(); console.log(acc.twice); acc.bump(); console.log(acc.v, acc.twice); acc.twice = 10; console.log(acc.v, Object.keys(acc).join());
const ar: any = new Arrow(); console.log(ar.v, ar.inc(), ar.v, Object.keys(ar).join(), ar.inc === ar.inc);
ar.extra = 5; const ar2: any = ar; console.log(ar2.extra, JSON.stringify(ar), ar instanceof Arrow);
