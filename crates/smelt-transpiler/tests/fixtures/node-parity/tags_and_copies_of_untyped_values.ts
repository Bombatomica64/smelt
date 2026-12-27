export {};
const g: any = { get first() { return 1; }, plain: 2, get last() { return this.plain + 1; } };
const target: any = { t: 1, set hit(v: number) { console.log("set", v); } };
const back = Object.assign(target, g, { hit: 5 });
console.log(back === target, target, Object.getOwnPropertyDescriptor(target, "first"));
class Box { items = [1, 2]; name = "n"; get size(): number { return 2; } grow(): void { this.items.push(3); } }
const box = new Box();
const clone = structuredClone(box);
const loose: any = structuredClone(box as any);
console.log(clone.items, clone.name, loose, "x");
console.log(loose);
console.log("size" in loose, "grow" in loose, loose instanceof Box, Object.getPrototypeOf(loose) === Object.prototype, loose.constructor === Object, Object.keys(loose));
const nested: any = structuredClone({ list: [box], map: new Map([["b", box]]), when: new Date(0), err: new RangeError("r"), re: /a/g });
console.log(nested.list[0], nested.list[0] instanceof Box, nested.map.get("b") instanceof Box, nested.when.getTime(), nested.err instanceof RangeError, nested.err.message, nested.re.test("a"));
const blob = new Blob(["hello"], { type: "text/plain" });
const file: any = new File(["abc"], "a.txt");
console.log(String(blob), String(file), `${blob}`, blob.toString(), "" + file, Object.prototype.toString.call(file));
console.log(String(new Map()), String(new Set() as any), `${new URLSearchParams("a=1")}`);
const tagged: any = { get [Symbol.toStringTag]() { return "Mine"; } };
class Tagged { get [Symbol.toStringTag](): string { return "Tag"; } }
console.log(String(tagged), String(new Tagged() as any), `${new Tagged()}`);
