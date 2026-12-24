// A record made from an `any` is that object: it lists the properties its type does
// not declare, and a write through either name reaches both.
type Plain = { size: number };
function show(n: string, f: () => unknown): void { console.log(n, f()); }
function text(p: Plain): string { return JSON.stringify(p); }
function keys(p: Plain): string { return Object.keys(p).join(); }
const late: any = { value: 1, size: 2 };
show("argument", () => text(late) + keys(late));
class Box { constructor(public plain: Plain) {} }
show("field", () => JSON.stringify(new Box(late).plain));
function make(): Plain { return late; }
show("return", () => JSON.stringify(make()));
show("loop", () => { let out = ""; const xs: any[] = [late]; for (const x of xs) { const p: Plain = x; for (const k in p) out += k; } return out; });
show("tuple", () => { const t: any = [late, 1]; const u: [Plain, number] = t; return JSON.stringify(u); });
show("map", () => { const m: any = new Map([["a", late]]); const n: Map<string, Plain> = m; return JSON.stringify(n.get("a")); });

interface Job { id: number; run: (n: number) => number }
interface Held { job: Job; tags: Map<string, number> }
function id<T>(x: T): T { return x; }
const raw: any = { extra: 1, id: 2, run: (n: number) => n + 1 };
show("direct", () => { const j: Job = raw; j.id = 5; return j.run(1) + JSON.stringify(j) + raw.id + ((j as unknown) === raw); });
show("in list", () => { const xs: any = [raw]; const js: Job[] = xs; js[0].id = 6; return js[0].run(1) + JSON.stringify(js) + raw.id; });
show("in generic", () => { const j = id<Job>(raw); j.id = 7; return j.run(1) + Object.keys(j).join() + raw.id; });
const held: any = { job: raw, tags: new Map([["a", 1]]), more: true };
show("map field", () => { const h: Held = held; h.job.id = 8; h.tags.set("b", 2); return JSON.stringify(h) + raw.id + held.tags.size + Object.keys(h).join(); });
show("maps in list", () => { const xs: any = [held]; const hs: Held[] = xs; hs[0].job.id = 9; return JSON.stringify(hs) + raw.id + hs[0].tags.size; });

async function later(): Promise<Plain> { return late; }
later().then((p) => console.log("promise", JSON.stringify(p)));
