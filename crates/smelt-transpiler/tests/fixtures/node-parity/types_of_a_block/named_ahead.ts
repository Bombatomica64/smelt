export {};
interface Item { n: number }
type Kind = "a" | "b";
class Base { v = 1 }
function body(): string {
  const read = (x: Outer): string => x.item.s + x.kinds.length;
  interface Outer { item: Item; kinds: Kind[] }
  interface Item extends Named { s: string }
  interface Named { name: string }
  type Kind = "x" | "y" | "z";
  return read({ item: { s: "s", name: "m" }, kinds: ["x", "z"] });
}
const arrow = (): number => {
  const count = (t: Tree): number => 1 + t.kids.reduce((a, k) => a + count(k.tree), 0);
  type Tree = { kids: Link[] };
  type Link = { tree: Tree; w: number };
  return count({ kids: [{ tree: { kids: [] }, w: 1 }, { tree: { kids: [] }, w: 2 }] });
};
const expr = function (): string {
  const show = (p: Pair<number>): string => `${p.left.v}/${p.right.v}`;
  type Pair<T> = { left: Cell<T>; right: Cell<T> };
  interface Cell<T> { v: T }
  return show({ left: { v: 1 }, right: { v: 2 } });
};
class K {
  m(): string {
    const f = (c: Conf): string => c.name + c.port;
    const conf = { name: "h", port: 80 };
    type Conf = typeof conf;
    return f(conf);
  }
}
function classes(): string {
  const f = (h: Holder): string => `${h.b.w} ${h.i.q}`;
  interface Holder { b: Base; i: Item }
  class Base { w = "w"; i: Item = { q: 7 } }
  interface Item { q: number }
  const b = new Base();
  return f({ b, i: b.i });
}
for (let i = 0; i < 2; i++) {
  const g = (x: Item): string => x.z.join("-");
  interface Item { z: number[] }
  console.log(g({ z: [i, i + 1] }));
}
const it: Item = { n: 3 }; const k: Kind = "a";
console.log(body(), arrow(), expr(), new K().m(), classes(), it.n, k, new Base().v);
switch (it.n) {
  case 3: {
    const g = (x: Item): string => x.y;
    type Item = { y: string };
    console.log(g({ y: "yy" }));
  }
}
