// A getter runs where a read of its name is written, whatever stores it, and a
// read of another name waits for the operation.
const log: string[] = [];
let n = 0;
const at = (name: string): number => { log.push(name); return ++n; };
const show = (...parts: unknown[]): void => { console.log(parts.join(" "), log.join()); log.length = 0; };
const o: any = { get a() { return at("a"); }, get 1() { return at("1"); }, plain: 5 };
const described = { get: () => at("b"), enumerable: true };
Object.defineProperty(o, "b", described);
Object.defineProperty(o, "c", { value: 7, writable: true });
Object.defineProperties(o, { d: { get() { return at("d"); } }, e: { value: 8 } });
interface Dial { level: number }
const dial: Dial = { get level() { return at("level"); } };
const loose: any = dial;
const typed: Record<string, number> = { get t() { return at("t"); }, u: 3 };
show(o.a, n);
show(o[1], n);
show(o.b, n);
show(o.d, n);
show(loose.level, n);
show(typed.t, n);
show(typed["t"], n);
show(o.plain, n, o.c, o.e, typed.u);
show(o.a === o.b, o.d < o.a, o[1] - loose.level);
const key = ["a", "b"][n % 2]!;
show(o[key], n);
show(o.missing || o.plain, o.plain || o.a, o.a && o.plain);
show(typed.none ?? typed.u, typed.u || typed.t);
o.plain = at("write");
show(o.plain, at("call"), o.plain);
export {};
