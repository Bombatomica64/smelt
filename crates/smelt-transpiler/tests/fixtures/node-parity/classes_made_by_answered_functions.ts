// A function that answers the one that makes the class: its own body runs at its own
// call, once.
type Made = new (...args: any[]) => object;
let calls = 0;
function tag(name: string) { calls++; return <T extends Made>(value: T) => class extends value { tag = name + calls; }; }
class A { a = 1; }
class B { b = 2; }
const TA = tag("a")(A);
const make = tag("b");
const TB = make(B);
const TT = tag("t")(TA);
console.log(new TA().tag, new TB().tag, new TB().b, new TT().tag, new TT().a, calls);

function outer(name: string) {
  const upper = name.toUpperCase();
  return function inner<T extends Made>(value: T, count: number) {
    return class extends value { text = upper + count; };
  };
}
const One = outer("x")(A, 1);
const Two = outer("y")(One, 2);
console.log(new One().text, new Two().text, new Two().a, new Two() instanceof One);
