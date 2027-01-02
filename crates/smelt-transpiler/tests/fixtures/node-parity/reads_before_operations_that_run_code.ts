// What a later operand runs or writes leaves the value an earlier one already read:
// `pair(o.n, emitter.emit("go"))` passes the `o.n` from before the listener.
import { EventEmitter } from "node:events";
function pair(a: unknown, b: unknown): string { return `${a}|${b}`; }
class Box { n = 1; list = [1, 2, 3]; }
const o = new Box();
let text = "a";
function* steps(): Generator<number> { o.n++; o.list[0] = o.n * 10; text += "s"; yield o.n; o.n++; yield o.n; }
console.log("next", pair(o.n, steps().next().value), pair(o.list[0], steps().next().value), pair(text, steps().next().value));
console.log("spread", pair(o.n, [...steps()].length), pair(o.list[0], [...steps()].length), pair(text, [...steps()].length));
console.log("from", pair(o.n, Array.from(steps()).length), pair(o.list[0], new Set(steps()).size));
const emitter = new EventEmitter();
emitter.on("go", () => { o.n++; o.list[0] = o.n * 100; text += "e"; });
console.log("emit", pair(o.n, emitter.emit("go")), pair(o.list[0], emitter.emit("go")), pair(text, emitter.emit("go")));
const controller = new AbortController();
controller.signal.addEventListener("abort", () => { o.n++; });
console.log("abort", pair(o.n, controller.abort()));
const second = new AbortController();
second.signal.addEventListener("abort", () => { o.list[0] = -1; });
console.log("abort", pair(o.list[0], second.abort()));
class Base { static make(): number { o.n++; return o.n; } }
class Derived extends Base { static make(): number { o.n += 10; o.list[0] = o.n; return o.n; } }
function dispatch(kind: typeof Base): string { return pair(o.n, kind.make()) + pair(o.list[0], kind.make()); }
console.log("static", dispatch(Base), dispatch(Derived));
const thing: any = { [Symbol.iterator]: function* () { o.n++; o.list[0] = 77; yield 1; } };
console.log("erased", pair(o.n, [...thing].length), pair(o.list[0], Array.from(thing).length));
console.log("replace", pair(o.n, "aa".replace(/a/g, () => { o.n++; return "b"; })), pair(o.list[0], "a".replace("a", () => { o.list[0] = 5; return "c"; })));
const pattern: any = { [Symbol.replace](s: string): string { o.n++; return s; } };
console.log("pattern", pair(o.n, "x".replace(pattern, "y")));
const form = new FormData(); form.append("a", "1");
console.log("sum", o.n + (steps().next().value as number) + o.n, [o.n, steps().next().value, o.n].join());
export {};
