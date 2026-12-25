let log: string[] = [];
function note<T>(name: string, value: T): T { log.push(name); return value; }
function flush(label: string): void { console.log(label, log.join(" ")); log = []; }
class Node1 {
  id: number; next: Node1 | undefined = undefined; items: (Node1 | undefined)[] = []; tag: string | undefined = undefined;
  constructor(id: number) { this.id = id; }
  go(): Node1 | undefined { log.push("go" + this.id); return this.next; }
  me(): Node1 { log.push("me" + this.id); return this; }
  add(a: number, b: number): number { log.push("add"); return this.id + a + b; }
  get peer(): Node1 | undefined { log.push("peer" + this.id); return this.next; }
  get run(): (() => Node1) | undefined { log.push("run" + this.id); const at = this.next; return at ? () => { log.push("call"); return at; } : undefined; }
}
const a = new Node1(1), b = new Node1(2), c = new Node1(3), d = new Node1(4);
a.next = b; b.next = c; c.next = d; a.items = [b, undefined, c]; b.tag = "bee";
function start(ok: boolean): Node1 | undefined { log.push("start"); return ok ? a : undefined; }
console.log(start(true)?.go()?.id); flush("two");
console.log(start(true)?.go()?.go()?.id); flush("three");
console.log(start(true)?.go()?.me().me().id); flush("plain tail");
console.log(start(true)?.go()?.go()?.go()?.go()?.id); flush("ends absent");
console.log(start(false)?.go()?.go()?.id); flush("starts absent");
console.log(start(true)?.items?.[note("index", 0)]?.go()?.id); flush("index");
console.log(start(true)?.items?.[note("hole", 1)]?.go()?.id); flush("hole");
console.log(start(false)?.items?.[note("skipped", 0)]?.id); flush("index skipped");
console.log(start(true)?.run?.()?.go()?.id); flush("called getter");
console.log(start(true)?.go()?.add(note("x", 1), note("y", 2))); flush("arguments");
console.log(start(false)?.go()?.add(note("x", 1), note("y", 2))); flush("arguments skipped");
if (start(true)?.go()?.tag) { log.push("then"); } flush("condition");
if (start(true)?.go()?.tag === "bee") { log.push("equal"); } flush("comparison");
console.log(start(true)?.go()?.go()?.tag ?? note("fallback", "none")); flush("coalesced");
console.log(start(true)?.go()?.tag ?? note("fallback", "none")); flush("not coalesced");
console.log(start(true)?.go()?.tag?.length, start(true)?.go()?.tag?.toUpperCase().length); flush("text tail");
console.log(start(true)?.peer?.peer?.me().id); flush("getters");
console.log(start(true)!.go()!.me()!.go()?.id); flush("asserted");
console.log((start(true)?.go())?.go()?.id); flush("parentheses");
