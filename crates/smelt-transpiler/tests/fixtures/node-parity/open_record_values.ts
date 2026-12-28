type Conf = { [k: string]: string | number | undefined; port: number; host?: string };
function show(c: Conf): string { return `${c.port.toFixed(0)}:${c.host ?? "-"}:${Object.keys(c).join()}`; }
// other records and literals given where one is wanted
type Plain = { port: number; host: string }; const plain: Plain = { port: 1, host: "h" };
console.log(show(plain), show({ port: 2, zone: "z" }), show({ zone: "z", host: "a", port: 3 }));
function mark(c: Conf): Conf { c.host = "marked"; c.seen = 1; return c; } const back = mark(plain); console.log(plain.host, JSON.stringify(plain), back === plain, back.seen);
const dict: Record<string, number> = { port: 4, x: 1 };
// decoded, cloned, frozen
const parsed: Conf = JSON.parse('{"b":1,"port":5,"a":"t","2":2}'); parsed.port += 1; parsed.c = 3; console.log(show(parsed), JSON.stringify(parsed), parsed.b, parsed["2"]);
const cloned = structuredClone(parsed); cloned.b = 100; delete cloned["a"]; console.log(JSON.stringify(cloned), JSON.stringify(parsed));
const assigned: Conf = Object.assign({ port: 0 }, parsed, { d: 4 }); console.log(JSON.stringify(assigned)); Object.assign(parsed, { host: "w", e: 5 }); console.log(parsed.host, parsed.e, Object.keys(parsed).join());
const made: Conf = { port: 9 }; for (const [k, v] of Object.entries(parsed)) if (k !== "port") made[k] = v; console.log(JSON.stringify(made));
console.log(Object.isFrozen(Object.freeze(made)), made.port);
// a class whose methods read and write the keys
class Store { [key: string]: unknown; count = 0; set(k: string, v: unknown): this { this[k] = v; this.count++; return this; } get(k: string): unknown { return this[k]; } has(k: string): boolean { return k in this; } }
const s = new Store().set("a", 1).set("b", "two"); console.log(s.count, s.get("a"), s.get("b"), s.a, s.has("b"), s.has("zz"), Object.keys(s).join(), JSON.stringify(s)); s.get("count"); s.set("count", 7); console.log(s.count);
class Bag2<T> { [key: string]: T | number; size: number; constructor(n: number) { this.size = n; } } const bag = new Bag2<string>(2); bag.first = "f"; bag["second"] = "s"; console.log(bag.size, bag.first, bag["second"], Object.keys(bag).join());
// through generic functions
function pick<T extends Conf>(o: T, k: string): string | number | undefined { return o[k]; } console.log(pick(parsed, "e"), pick(parsed, "none"));
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; } console.log(get(parsed, "port"), get(parsed, "c"));
const all: { [id: string]: Conf } = { one: parsed }; all.two = { port: 8, extra: "e" }; for (const id in all) console.log(id, show(all[id]!)); all["two"]!["extra"] = 1; console.log(all.two.extra);
// nested, optional and readonly
interface Tree { readonly [k: string]: Tree | string | undefined; readonly label: string } const tree: Tree = { label: "root", left: { label: "l" } }; const left = tree.left; console.log(typeof left === "object" ? left.label : left, tree["right"], Object.keys(tree).length);
interface Handlers { [event: string]: ((n: number) => number) | undefined; click: (n: number) => number } const h: Handlers = { click: (n) => n + 1 }; h.key = (n) => n * 2; console.log(h.click(1), h.key?.(4), h["none"]?.(1), h["click"]!(5), Object.keys(h).join());
const map = new Map<string, Conf>([["m", parsed]]); map.get("m")!.f = 6; console.log(parsed.f, map.get("m") === parsed); const { port, ...others } = parsed; console.log(port, Object.keys(others).join()); let n = 0; for (const v of Object.values(parsed)) n += typeof v === "number" ? v : 0; console.log(n, dict.port);
