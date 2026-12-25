// A function VALUE beside a getter at the same property.
export {};
interface L {
  v: number | (() => number);
}
const a: L = {
  get v() {
    return 3;
  },
};
const b: L = { v: () => 5 };
console.log(typeof a.v, typeof b.v);
interface U {
  v: unknown;
}
const c: U = {
  get v() {
    return 1;
  },
};
const d: U = { v: () => 6 };
console.log(typeof c.v, typeof d.v);
d.v = (): unknown => 7;
console.log(typeof d.v);
const e: U = {
  get v() {
    return 2;
  },
  set v(x) {
    console.log("set", typeof x);
  },
};
e.v = (): unknown => 8;
console.log(typeof e.v);
const f: U = { v: 1 };
f.v = (): unknown => 9;
console.log(typeof f.v, typeof (f.v as () => unknown)());
