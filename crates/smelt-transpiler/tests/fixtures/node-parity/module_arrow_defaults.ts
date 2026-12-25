// A module arrow types a parameter with a default and no annotation as every other function does.
export const one = (s: string, r = /a/g) => s.replace(r, "b");
export const four = (n = 1, d = new Date(0), m = new Map<string, number>(), t = "x") =>
  `${n}${d.getTime()}${m.size}${t}`;
class C {
  v = 1;
}
export const five = (c = new C()) => c.v;
export const six = (o = { a: 1 }, l = [1, 2], u = new URL("http://a.b"), f = (x: number) => x + 1) =>
  o.a + l.length + u.href.length + f(1);
const seven = (r = /b/) => r.test("b");
const g = /c/;
const eight = (r = g) => r.source;
class K {
  m = (r = /d/) => r.test("d");
  n(r = /d/) {
    return r.test("d");
  }
}
const inner = (): boolean => {
  const nine = (r = /e/) => r.test("e");
  return nine();
};
console.log(one("aa"), four(), five(), six(), seven(), eight(), new K().m(), new K().n(), inner());
// Passed, omitted and `undefined` arguments; a default that reads an earlier parameter; a block body.
console.log(four(2), four(undefined, new Date(5)), four(3, undefined, new Map([["k", 1]]), "y"));
const made = new C();
made.v = 7;
console.log(five(made), five(undefined), one("cc", /c/), eight(/z/), seven(/z/));
export const spread = (n = 2, twice = n * 2, xs = [n, twice]) => {
  xs.push(n);
  return xs.join();
};
console.log(spread(), spread(5), spread(1, 9), spread(1, undefined, [0]));
const held = [four, (n = 4) => `${n}`];
console.log(held.map((f) => f()).join(), [1, 2].map((n) => four(n)).join());
const later = () => ahead() + ahead("b");
const ahead = (s = "a") => s + s;
console.log(later(), four.length, spread.length);
// An object or a list, whole or taken apart: in a module, a declaration, a class and a nested arrow.
export const whole = (o = { a: 1 }) => o.a;
export const taken = ([x, y] = [1, 2]) => x + y;
export const parts = ({ a, b } = { a: 1, b: 2 }) => a - b;
function declared(o = { a: 1 }) {
  return o.a;
}
class Forms {
  held = (o = { a: 1 }) => o.a;
}
const nested = (): number => {
  const own = (o = { a: 1 }) => o.a;
  return own() + own({ a: 2 });
};
console.log(whole(), whole({ a: 4 }), taken(), taken([4, 5]), parts(), parts({ a: 9, b: 1 }));
console.log(declared(), new Forms().held(), new Forms().held({ a: 3 }), nested());
