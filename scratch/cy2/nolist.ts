class A { constructor(public b: B) {} }
class B { constructor(public a: A) {} }
const l: A[] = [];
const x = l[0];
console.log(x);
console.log(l.pop(), l.find((v) => v.b.a === v));
