// `{}` as a bound, a default and an intersection member of a type parameter asks nothing of the type.
type Props<P = {}> = P & { id: number };
function make<P extends {}>(props: Props<P>): string {
  return Object.keys(props).sort().join();
}
console.log(make({ id: 1, a: 2 }), make({ id: 3 }));
const bare: Props = { id: 4 };
console.log(bare.id, JSON.stringify(bare));
interface Component<P = {}, S = {}> {
  props: P;
  state: S;
  render(): string;
}
const c: Component<{ w: number }> = {
  props: { w: 3 },
  state: {},
  render() {
    return "w" + this.props.w;
  },
};
console.log(c.render(), JSON.stringify(c.state), c.props.w + 1);
const d: Component = { props: 1, state: "s", render: () => "d" };
console.log(d.props, d.state, d.render());
function isPresent<T>(value: T): value is T & {} {
  return value !== null && value !== undefined;
}
const some = [1, null, 2, undefined].filter(isPresent);
console.log(some, some.length);
function defined<T extends {}>(value: T | null | undefined, fallback: T): T {
  return value ?? fallback;
}
console.log(defined(null, 3) + 1, defined("a", "b").length, defined(undefined, [1])[0]);
type Simplify<T> = { [K in keyof T]: T[K] } & {};
const s: Simplify<{ a: number } & { b: string }> = { a: 1, b: "x" };
console.log(s.a + 1, s.b.length);
class Bag<T extends {} = {}> {
  items: T[] = [];
  add(item: T): this {
    this.items.push(item);
    return this;
  }
}
console.log(
  new Bag().add(1).add("two").add({ three: 3 }).items,
  new Bag<number>().add(2).items[0] + 1,
);
function merge<A extends {}, B extends {}>(a: A, b: B): A & B {
  return Object.assign({}, a, b);
}
const m = merge({ p: 1 }, { q: "z" });
console.log(m.p + 1, m.q.length);
const id = <T>(x: T & {}): T & {} => x;
console.log(id(3) + 1, id("s").length, id({ k: 1 }).k);
