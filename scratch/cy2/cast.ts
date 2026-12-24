class A { constructor(public b: B) {} }
class B { constructor(public a: A) {} }
const raw: any = { b: undefined };
const a = new A(raw.b);
console.log(a.b === undefined);
const b = new B(a);
a.b = b;
console.log(a.b.a === a);
const d = JSON.parse('{"b":{"a":null}}') as A;
console.log(d.b.a === null);
