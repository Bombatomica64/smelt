// The same without a value of no static type.
type Numbers = Record<string, string | number>;
type Flags = Record<string, string | boolean>;
const own: Record<string, string> = { a: "1" };
const numbers: Numbers = own;
const flags: Flags = own;
flags["b"] = true; numbers["n"] = 1; own["c"] = "c";
console.log(flags["b"], numbers["n"], numbers["c"], flags["c"], own["a"], Object.keys(own).join());
class Bag { items: Record<string, string> = {}; asNumbers(): Numbers { return this.items; } asFlags(): Flags { return this.items; } }
const bag = new Bag();
bag.asFlags()["f"] = false; bag.asNumbers()["n"] = 3; bag.items["s"] = "s";
console.log(Object.keys(bag.items).join(), bag.asFlags()["f"], bag.asNumbers()["n"], bag.asNumbers()["s"]);
