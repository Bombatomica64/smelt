type Options = { host: string; port: number; labels: Record<string, string> };
interface Base { id: number }
interface Child extends Base { title: string; parent: Child | null }
interface Box<T> { value: T; size: number }
type Shape = { kind: "circle"; radius: number } | { kind: "square"; side: number; unit: string };
function show(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
function connect(options: Options): string { return `${options.host}:${options.port}`; }
function complete(): Options { const o = {} as Options; o.host = "h"; o.port = 1; o.labels = { a: "b" }; return o; }
function partly(full: boolean): Options { const o = { host: "x" } as Options; if (full) { o.port = 9; } return o; }
class Holder { options: Options = {} as Options; set(port: number): this { this.options.port = port; return this; } }
function child(): Child { return { title: "c" } as Child; }
function box(): Box<string> { return { value: "v" } as Box<string>; }
function shape(): Shape { return { kind: "square", side: 2 } as Shape; }
function inline(): { a: number; b: string } { return { a: 1 } as { a: number; b: string }; }
function area(value: Shape): string { return value.kind === "square" ? `${value.side}${value.unit}` : `${value.radius}`; }
const shared = { host: "shared" } as Options;
const list = [{ host: "l1" }, { host: "l2", port: 2 }] as Options[];
const byName: Record<string, Options> = { one: { host: "o" } as Options };
let later = { host: "let" } as Options;
later.port = 5;
show("connect", () => connect({ host: "c" } as Options));
show("complete", () => connect(complete()) + JSON.stringify(complete()));
show("partly", () => connect(partly(true)) + connect(partly(false)) + JSON.stringify(partly(false)));
show("holder", () => JSON.stringify(new Holder().set(3).options));
show("child", () => JSON.stringify(child()) + (child().parent === undefined) + child().id);
show("box", () => JSON.stringify(box()) + box().size + box().value.length);
show("shape", () => area(shape()) + JSON.stringify(shape()));
show("circle", () => area({ kind: "circle", radius: 3 }));
show("inline", () => JSON.stringify(inline()) + inline().b);
show("shared", () => Object.keys(shared).join() + shared.port);
show("list", () => list.map((o) => o.port).join() + JSON.stringify(list));
show("record", () => JSON.stringify(byName) + byName.one.port);
show("later", () => JSON.stringify(later));
show("partial", () => { const p: Partial<Options> = shared; return Object.keys(p).length; });
show("pick", () => { const p: Pick<Options, "port" | "host"> = shared; return `${p.port} ${p.host}`; });
show("copy", () => JSON.stringify(Object.assign({}, shared, { port: 4 })));
show("clone", () => JSON.stringify(structuredClone(shared)));
show("parse", () => { const o = JSON.parse('{"host":"j"}') as Options; return o.host; });
show("same", () => { const a = shared; a.port = 8; return shared.port; });
