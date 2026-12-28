// `{}` and `Object` are the types of every value but `null` and `undefined`: what a slot of one holds is
// used as it is, and a narrower type is asked of the value.
const point = { x: 1, y: 2 };
const held: {} = point;
console.log(
  Object.keys(held).join(),
  Object.entries(held).length,
  "x" in held,
  JSON.stringify({ ...held, z: 3 }),
);
for (const key in held) console.log(key);
console.log(
  held.toString(),
  String(held),
  `${held}`,
  held.constructor === Object,
  held.hasOwnProperty("x"),
);
const five: {} = 5;
console.log(five.toString(), five.valueOf() === 5, five === 5, (five as number) + 1);
const text: Object = "abc";
console.log((text as string).length, text.toString(), text === "abc");
const fn: {} = (n: number) => n * 2;
console.log(typeof fn, (fn as (n: number) => number)(4));
const when: {} = new Date(0);
console.log(when instanceof Date, JSON.stringify(when));
const list: {} = [1, 2];
console.log(Array.isArray(list), JSON.stringify(list), Object.keys(list).join());
class Dog {
  name = "rex";
  bark(): string {
    return this.name + "!";
  }
}
const dog: {} = new Dog();
console.log(dog instanceof Dog ? dog.bark() : "no", dog);
const sym: {} = Symbol("s");
console.log(typeof sym);
const big: {} = 10n;
console.log(typeof big, big);
const flag: {} = false;
console.log(flag ? "true" : "false", !flag);
const zero: {} = 0;
console.log(zero ? "yes" : "no", zero || "or", zero ?? "nn");
