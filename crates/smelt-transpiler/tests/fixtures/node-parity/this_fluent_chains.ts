// A method declared to answer `this` answers the receiver at its own type: a chain on a subclass reaches the methods of the subclass.

class Plain { n = 0; up(): this { this.n++; return this; } }
class Gen<T> { xs: T[] = []; put(x: T): this { this.xs.push(x); return this; } len(): number { return this.xs.length; } }
class GenSelf<T> { xs: T[] = []; put(x: T): GenSelf<T> { this.xs.push(x); return this; } }
console.log(new Plain().up().up().n);
const g = new Gen<number>().put(1).put(2);
console.log(g.len(), g.xs[1]);
console.log(new GenSelf<number>().put(1).put(2).xs.length);
abstract class Query {
  protected parts: string[] = [];
  where(p: string): this { this.parts.push(p); return this; }
  abstract text(): string;
}
class Select extends Query {
  limitTo = 0;
  limit(n: number): this { this.limitTo = n; return this; }
  text(): string { return `${this.parts.join(" and ")} limit ${this.limitTo}`; }
}
class Paged extends Select {
  page = 1;
  override where(p: string): this { super.where(p + "!"); return this; }
  at(n: number): this { this.page = n; return this; }
}
console.log(new Select().where("a").limit(3).where("b").text());
const p = new Paged().where("a").limit(2).at(4).where("z");
console.log(p.text(), p.page, p instanceof Paged);
const q: Query = p.where("k");
console.log(q === p, q.where("m").text());
function twice<Q extends Query>(x: Q): Q { return x.where("t").where("u"); }
console.log(twice(new Select()).limit(9).text());
const make = (x: Select) => x.limit(1);
console.log(make(p) === p, make(p).limitTo);
