// `Reflect.deleteProperty`, called, read as a value and behind a proxy's trap.
class DeletableInner {
  x?: string = "x";
  n = 1;
}
let reads = 0;
const inner = new DeletableInner();
const holder: any = {
  get box() {
    reads += 1;
    return inner;
  },
  plain: { k: 1 } as any,
};
const seen: string[] = [];
const p: any = new Proxy({ a: 1, b: 2 } as any, {
  deleteProperty(target, key) {
    seen.push(String(key));
    return Reflect.deleteProperty(target, key);
  },
});
console.log(delete p.a, seen, "a" in p);
console.log(delete holder.box.x, reads, inner.x, Object.keys(inner));
console.log(delete holder.plain.k, delete holder.plain.missing, holder.plain);
const wrap: any = { p };
console.log(delete wrap.p.b, seen);
const refusing: any = new Proxy({ a: 1 } as any, {
  deleteProperty() {
    return false;
  },
});
console.log(Reflect.deleteProperty(refusing, "a"), "a" in refusing);
const bare: any = new Proxy({ a: 1, b: 2 } as any, {});
console.log(Reflect.deleteProperty(bare, "a"), Object.keys(bare));

const counts: Record<string, number> = { a: 1, b: 2 };
console.log(Reflect.deleteProperty(counts, "a"), Reflect.deleteProperty(counts, "zz"), counts);
const typed = new DeletableInner();
console.log(Reflect.deleteProperty(typed, "x"), typed.x, "x" in typed, typed);
interface Options {
  a?: number;
  b: string;
}
const options: Options = { a: 1, b: "b" };
const name = ["a", "b"][reads - 1];
console.log(Reflect.deleteProperty(options, name), options.a, Object.keys(options));
const list = [1, 2, 3];
console.log(Reflect.deleteProperty(list, 1), list.length, 1 in list);
const mark = Symbol("mark");
const marked: any = { [mark]: 1, z: 2 };
console.log(Reflect.deleteProperty(marked, mark), marked);
const remove = Reflect.deleteProperty;
const loose: any = { q: 1, r: 2 };
console.log(remove(loose, "q"), loose, remove.name, remove.length);
console.log(
  [["r"]].map((keys) => keys.map((key) => Reflect.deleteProperty(loose, key))),
  loose,
);
let order = "";
const say = <T>(label: string, value: T): T => {
  order += label;
  return value;
};
console.log(Reflect.deleteProperty(say("t", loose), say("k", "none")), order);
const array: any = [1, 2, 3];
console.log(delete array[1], array.length, array[1], Reflect.deleteProperty(array, 0), array[0], array[2]);

export {};
