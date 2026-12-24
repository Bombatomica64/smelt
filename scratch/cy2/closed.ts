// Every constructor sets its fields, and the cycle closes all the same.
class Me { self: Me; n = 1; constructor() { this.self = this; } }
const m = new Me(); m.self.self.n = 2; console.log(m.self === m, m.n, m.self.self.self.n);
class A { constructor(public b: B) {} }
class B { a: A = new A(this); tag = "b"; }
const b = new B(); console.log(b.a.b === b, b.a.b.a.b.tag); b.a = new A(b); console.log(b.a.b === b);
interface Ring { next: Ring; n: number }
class Link { constructor(public n: number) {} get next(): Ring { return this; } }
function walk(r: Ring): number { return r.next.next.n; }
const link = new Link(3); console.log(walk(link), link.next === link);
console.log(m, b);
const two = [new Me(), new Me()]; console.log(two[0] === two[1], two[0].self === two[0], two.length);
