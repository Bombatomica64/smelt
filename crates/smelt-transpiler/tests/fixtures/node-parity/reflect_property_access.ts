// `Reflect.get`, `set`, `has`, `deleteProperty` and `ownKeys` work on records, dictionaries, lists and instances.
interface P {
  a: number;
  b?: string;
}
function row(name: string, run: () => void): void {
  try {
    run();
  } catch (e) {
    console.log(name, "threw", e instanceof TypeError);
  }
}
const p: P = { a: 1 };
const key: string = Object.keys(p)[0] ?? "z";
row("get", () => {
  console.log("get", Reflect.get(p, "a"), Reflect.get(p, key), Reflect.get(p, "zz"));
});
row("has", () => {
  console.log("has", Reflect.has(p, "b"), Reflect.has(p, key), Reflect.has(p, "toString"));
});
row("set", () => {
  console.log("set", Reflect.set(p, "b", "x"), p.b, Reflect.set(p, key, 5), p.a);
});
row("own", () => {
  console.log("own", Reflect.ownKeys(p).join());
});
row("del", () => {
  console.log(
    "del",
    Reflect.deleteProperty(p, "b"),
    "b" in p,
    p.b,
    Reflect.deleteProperty(p, "nope"),
  );
});
row("new", () => {
  console.log("new", Reflect.set(p, "fresh", 1), Object.keys(p).join(), JSON.stringify(p));
});
row("ext", () => {
  console.log("ext", Reflect.isExtensible(p));
});
const d: Record<string, number> = { x: 1 };
row("dict", () => {
  console.log(
    "dict",
    Reflect.get(d, "x"),
    Reflect.has(d, "x"),
    Reflect.set(d, "y", 2),
    d.y,
    Reflect.deleteProperty(d, "x"),
    Object.keys(d).join(),
  );
});
const l: number[] = [1, 2];
row("list", () => {
  console.log(
    "list",
    Reflect.get(l, 0),
    Reflect.has(l, 1),
    Reflect.set(l, 0, 7),
    l[0],
    Reflect.get(l, "length"),
  );
});
class C {
  n = 1;
  get twice(): number {
    return this.n * 2;
  }
  hi(): string {
    return "hi";
  }
}
const c = new C();
row("class", () => {
  console.log(
    "class",
    Reflect.get(c, "twice"),
    Reflect.has(c, "hi"),
    Reflect.set(c, "n", 4),
    c.twice,
    Reflect.ownKeys(c).join(),
  );
});
