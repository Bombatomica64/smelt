// `Reflect.deleteProperty` answers `false` for a property of a sealed or frozen object, where `delete` throws.
class SealedPair {
  a?: number = 1;
  b = 2;
}
const c = new SealedPair();
Object.freeze(c);
console.log(Reflect.deleteProperty(c, "a"), Reflect.deleteProperty(c, "none"), c);
const sealed: any = Object.seal({ k: 1 });
console.log(Reflect.deleteProperty(sealed, "k"), sealed);
const open: any = { k: 1 };
console.log(Reflect.deleteProperty(open, "k"), open);
try {
  delete sealed.k;
  console.log("deleted");
} catch (e) {
  console.log(e instanceof TypeError);
}

export {};
