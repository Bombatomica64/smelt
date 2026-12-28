// A class a function returns, by itself or in an object, is another class at each call.
function part_c1() {
  function make(n: number) {
    class Local { constructor(public x: number) {} get() { return this.x + n; } }
    return Local;
  }
  const A = make(1), B = make(2);
  const a = new A(3), b = new B(3);
  console.log(a.get(), b.get(), a instanceof A, a instanceof B, b instanceof B, A === B, A === A);
  console.log(a.constructor === A, a.constructor === B, A.name, A.length);
}
part_c1();
function part_c2() {
  function plain() { class P { constructor(public x: number) {} } return P; }
  const P = plain(), Q = plain();
  const p = new P(1);
  console.log(p.constructor === P, p.constructor === Q, p instanceof P, p instanceof Q, P === Q, P.name);
}
part_c2();
function part_c4() {
  function kit() { class Local { constructor(public n: number) {} twice() { return this.n * 2; } } return { Local, tag: "k" }; }
  const one = kit(), two = kit();
  const v = new one.Local(3);
  console.log(v.twice(), v instanceof one.Local, v instanceof two.Local, one.tag, new (kit().Local)(4).twice());
}
part_c4();
// The base of a class at module level.
function mk() { class B { size(): number { return 4; } } return B; }
class Tree extends mk() {}
console.log(new Tree().size(), new Tree() instanceof Tree);
