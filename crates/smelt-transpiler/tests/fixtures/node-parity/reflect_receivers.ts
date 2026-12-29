// A getter and a setter get the receiver; a write that is refused answers `false`.
const o: any = {
  base: 1,
  get v(): number {
    return this.base;
  },
  set w(x: number) {
    this.base = x;
  },
  get ro(): number {
    return 5;
  },
};
const other: any = { base: 7 };
console.log(
  Reflect.get(o, "v"),
  Reflect.get(o, "v", other),
  Reflect.set(o, "w", 3, other),
  other.base,
  o.base,
  Reflect.set(o, "ro", 1),
  Reflect.set(o, "n", 2, other),
  o.n,
  other.n,
);
const frozen = Object.freeze({ a: 1 });
console.log(
  Reflect.set(frozen, "a", 2),
  Reflect.set(frozen, "b", 2),
  frozen.a,
  Reflect.isExtensible(frozen),
);
const shut: any = { a: 1 };
console.log(
  Reflect.preventExtensions(shut),
  Reflect.set(shut, "b", 2),
  Reflect.set(shut, "a", 2),
  shut,
  Reflect.isExtensible(shut),
);
console.log(Reflect.getOwnPropertyDescriptor(shut, "a"), Reflect.setPrototypeOf(o, null));
const fs = { get: Reflect.get, set: Reflect.set };
const t: any = { k: 1 };
console.log(fs.set(t, "k", 4), fs.get(t, "k"), fs.get.length, fs.set.length);
