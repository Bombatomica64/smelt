type Maker = new (...args: any[]) => { show(): string };
class A {
  show() {
    return "a";
  }
}
class B {
  show() {
    return "b";
  }
}
let asked = 0;
const tag = (label: string) => {
  asked += 1;
  return <T extends Maker>(Base: T) =>
    class Tagged extends Base {
      static label = label;
      show() {
        return label + super.show();
      }
    };
};
// What the outer function did runs once for the whole list.
for (const C of [A, B].map(tag("x"))) console.log(new C().show(), C.label, C.name, asked);
const at = (first: boolean) => (first ? A : B);
console.log(new (tag("y")(at(true)))().show(), new (tag("z")(at(false)))().show(), asked);
const use = tag("u");
for (const C of [A, B]) console.log(new (use(C))().show(), asked);
console.log(new (use(A))().show(), new (tag("v")(B))().show(), asked);
function named(label: string) {
  return function <T extends Maker>(Base: T) {
    return class extends Base {
      show() {
        return label + "/" + super.show();
      }
    };
  };
}
for (const C of [B, A].map(named("n"))) console.log(new C().show());
