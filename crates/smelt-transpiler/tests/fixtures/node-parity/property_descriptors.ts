// A descriptor defines an accessor, a read-only value, or refuses; `getOwnPropertyDescriptor` says which.
let calls = 0;
const o: any = { base: 2 };
Object.defineProperty(o, "twice", {
  get() {
    calls++;
    return this.base * 2;
  },
  set(v: number) {
    this.base = v;
  },
  enumerable: true,
  configurable: true,
});
console.log(o.twice, calls);
o.base = 5;
console.log(o.twice, calls);
o.twice = 7;
console.log(o.base, o.twice, JSON.stringify(o));
const d = Object.getOwnPropertyDescriptor(o, "twice")!;
console.log(typeof d.get, typeof d.set, d.enumerable, d.configurable, "value" in d);
console.log(Object.getOwnPropertyDescriptor(o, "base"), Object.getOwnPropertyDescriptor(o, "none"));
const r: any = {};
Object.defineProperty(r, "c", { value: 1 });
console.log(Object.getOwnPropertyDescriptor(r, "c"));
try {
  r.c = 2;
} catch (e) {
  console.log((e as Error).message);
}
console.log(r.c, Reflect.set(r, "c", 3), r.c);
try {
  Object.defineProperty(r, "c", { value: 2 });
} catch (e) {
  console.log((e as Error).message);
}
console.log(
  Reflect.defineProperty(r, "c", { value: 2 }),
  Reflect.defineProperty(r, "c", { value: 1 }),
  Reflect.defineProperty(r, "d", { value: 1, enumerable: true }),
  r,
);
const f = Object.freeze({ a: 1 });
console.log(Object.getOwnPropertyDescriptor(f, "a"), Reflect.defineProperty(f, "b", { value: 1 }));
try {
  Object.defineProperty(1 as any, "a", { value: 1 });
} catch (e) {
  console.log((e as Error).message);
}
export {};
