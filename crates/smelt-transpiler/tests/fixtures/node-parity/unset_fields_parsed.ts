// A required field the parsed text leaves out is `undefined`.
class A { b!: B; n = 1; }
class B { a!: A; }
const a = JSON.parse('{"n":2}') as A;
console.log(a.n, a.b === undefined);
const c = JSON.parse('{"n":3,"b":{}}') as A;
console.log(c.n, c.b === undefined, c.b.a === undefined);
class Left { constructor(public right: Right) {} }
class Right { constructor(public left: Left) {} }
const d = JSON.parse('{"right":{"left":null}}') as Left;
console.log(d.right.left === null);
