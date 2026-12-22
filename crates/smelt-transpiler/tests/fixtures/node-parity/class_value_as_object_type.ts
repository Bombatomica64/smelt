// A class value read through an object type sees its static fields.
class Config {
  static version = 3;
  static label(): string { return "cfg"; }
}
interface HasVersion { version: number }
function show(v: HasVersion): number { return v.version; }
console.log(show(Config));
const ref: { version: number } = Config;
console.log(ref.version);
class Pair {
  static left = 1;
  static right = 2;
}
const sides: { left: number; right: number } = Pair;
console.log(sides.left + sides.right);
const asRecord = Config as unknown as Record<string, number>;
console.log(asRecord["version"], asRecord["missing"] === undefined);
const plain: { version: number } = { version: 9 };
console.log(plain.version);
