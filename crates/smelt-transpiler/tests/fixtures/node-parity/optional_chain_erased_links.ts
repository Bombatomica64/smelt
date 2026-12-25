let log: string[] = [];
function note<T>(name: string, value: T): T { log.push(name); return value; }
function flush(label: string): void { console.log(label, log.join(" ")); log = []; }
interface Leaf { size: number; name?: string }
interface Branch { leaf?: Leaf; cut(): Leaf | undefined; grow?(by: number): Branch | null }
function leaf(size: number): Leaf { return { size, name: "n" + size }; }
function branch(depth: number): Branch {
  const own = leaf(depth);
  return { leaf: own, cut: () => note("cut", depth > 0 ? own : undefined), grow: depth > 1 ? (by) => note("grow", branch(by)) : undefined };
}
function root(depth: number): Branch | null { return note("root", depth < 0 ? null : branch(depth)); }
console.log(root(2)?.cut()?.size); flush("closure");
console.log(root(0)?.cut()?.size); flush("closure absent");
console.log(root(2)?.grow?.(note("by", 3))?.cut()?.name?.length); flush("optional method");
console.log(root(1)?.grow?.(note("by", 3))?.cut()?.name?.length); flush("optional method absent");
console.log(root(-1)?.grow?.(note("by", 3))?.cut()?.name?.length); flush("absent root");
const lists: Record<string, number[][] | undefined> = { a: [[1, 2], [3]] };
function table(): Record<string, number[][] | undefined> { return note("table", lists); }
console.log(table()["a"]?.[note("i", 0)]?.[note("j", 1)]?.toFixed(1)); flush("nested lists");
console.log(table()["b"]?.[note("i", 0)]?.[note("j", 1)]?.toFixed(1)); flush("nested lists absent");
function first(text: string): string | undefined { return note("first", text ? text[0] : undefined); }
console.log(first("abc")?.toUpperCase()?.concat(note("arg", "!"))?.length); flush("text");
const nothing: any = null, thing: any = { go: () => { note("go", 0); return { back: () => note("back", 7) }; } };
console.log(nothing?.go()?.back()); flush("any absent");
console.log(thing?.go()?.back()); flush("any");
let total = 0;
for (const at of [branch(1), branch(0)]) { total += at.cut()?.size ?? note("zero", 0); }
console.log(total); flush("loop");
while (root(1)?.cut()?.size !== 1) { log.push("never"); } flush("loop condition");
