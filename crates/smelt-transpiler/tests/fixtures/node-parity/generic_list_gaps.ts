// A generic list grown past its end, where `T` stands for a type that has no absence.
// Node leaves empty slots, which read as `undefined`; the list holds the default of
// that type there (docs/null-and-undefined.md).
export {};
function put<T>(items: T[], at: number, x: T): number {
  items[at] = x;
  let missing = 0;
  for (const item of items) { if (item === undefined) { missing++; } }
  return missing * 10 + items.length;
}
console.log(put(["a"], 3, "b"), put([true], 2, false), put([{ k: 1 }], 3, { k: 2 }));

const words = ["a"];
put(words, 3, "d");
console.log(words.length, words[0], words[3]);

function putObject<T extends object>(items: T[], at: number, x: any): number {
  items[at] = x;
  let missing = 0;
  for (const item of items) { if (item === undefined) { missing++; } }
  return missing * 10 + items.length;
}
console.log(putObject([{ k: 1 }], 3, { k: 2 }));

class Slots<T> {
  items: T[] = [];
  put(at: number, x: T): this { this.items[at] = x; return this; }
  missing(): number { let c = 0; for (const o of this.items) if (o === undefined) c++; return c * 10 + this.items.length; }
}
console.log(new Slots<string>().put(2, "a").missing());
