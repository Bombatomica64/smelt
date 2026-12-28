// A function of a builtin read as a value does what its call does.
const describe = (held: any): string => `${typeof held} ${held?.name} ${held?.length}`;

const functions: any = {
  ownKeys: Reflect.ownKeys,
  prototypeOf: Reflect.getPrototypeOf,
  names: Object.getOwnPropertyNames,
  symbols: Object.getOwnPropertySymbols,
  define: Object.defineProperty,
  defineAll: Object.defineProperties,
  all: Promise.all,
  allSettled: Promise.allSettled,
  any: Promise.any,
  race: Promise.race,
};
for (const key of Object.keys(functions)) console.log(key, describe(functions[key]));

const mark = Symbol("mark");
const held: any = { a: 1, [mark]: 2 };
console.log(functions.ownKeys(held), functions.names(held), functions.symbols(held));
class Made {}
console.log(functions.prototypeOf(new Made()) === Made.prototype);
console.log([{ x: 1 }, { y: 2 }].map(Object.getOwnPropertyNames));
functions.define(held, "b", { value: 5, enumerable: true, writable: true, configurable: true });
functions.define(held, mark, { value: 7, enumerable: true, writable: true, configurable: true });
functions.defineAll(held, { c: { value: 6, enumerable: true, writable: true, configurable: true } });
console.log(held.a, held.b, held.c, held[mark], Object.keys(held));

const push: any = Array.prototype.push;
const list: any = [1];
console.log(push.call(list, 2, 3), list, describe(push));
console.log(describe(Array.prototype.map), describe(Array.prototype.reduce), describe(String.prototype.padStart));
const map: any = Array.prototype.map;
const reduce: any = Array.prototype.reduce;
const upper: any = String.prototype.toUpperCase;
const fixed: any = Number.prototype.toFixed;
console.log(map.call([1, 2], (x: number) => x * 2), reduce.apply([1, 2, 3], [(a: number, b: number) => a + b, 10]));
console.log(upper.call("abc"), fixed.call(1.005, 1), (Array.prototype.slice as any).bind([1, 2, 3], 1)());
console.log(map === (Array.prototype as any).map, map === ([] as any).map, (Array.prototype as any).missing);
console.log(Array.prototype.concat.call([1], [2], 3), Array.prototype.indexOf.call(["a", "b"], "b"));
try {
  map(1);
} catch (error) {
  console.log((error as Error).name);
}

const main = async (): Promise<void> => {
  const later: any = [Promise.resolve(1), 2, Promise.resolve("three")];
  console.log(await functions.all.call(Promise, later));
  console.log(await functions.race.call(Promise, later), await functions.any.call(Promise, later));
  const mixed = (): any => [Promise.reject(new Error("first")), Promise.resolve("second")];
  console.log(await functions.any.call(Promise, mixed()));
  try {
    console.log(await functions.race.call(Promise, mixed()));
  } catch (error) {
    console.log((error as Error).message);
  }
  const settled: any = await functions.allSettled.call(Promise, [Promise.resolve(1), Promise.reject(new Error("no"))]);
  console.log(settled.length, settled[0], settled[1].status, settled[1].reason.message);
};
void main();
export {};
