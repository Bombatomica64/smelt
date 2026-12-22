// `callee?.(args)` where the callee is a value: a call result, an element, an
// asserted, conditional or logical expression. The callee is evaluated once, the
// arguments only when it is present.
type Typed = (n: number) => number;
let log: string[] = [];
function arg(n: number): number { log.push(`arg${n}`); return n; }
function make(on: boolean): Typed | undefined { log.push("make"); return on ? (n) => n * 2 : undefined; }
function makeNull(on: boolean): Typed | null { return on ? (n) => n * 3 : null; }
console.log(make(false)?.(arg(4)), make(true)?.(arg(5)));
console.log(log.join(",")); log = [];
console.log(makeNull(false)?.(1), makeNull(true)?.(1));
const direct = make(false)?.(4);
console.log(direct === undefined, direct ?? "none");
const table: Record<string, Typed> = { a: (n) => n + 1 };
const list: (Typed | undefined)[] = [undefined, (n) => n + 7];
console.log(list[0]?.(arg(1)), list[1]?.(arg(2)), table["zz"]?.(3), table["a"]?.(3));
console.log(log.join(",")); log = [];
function asserted(v: unknown): number | undefined { return (v as Typed | undefined)?.(arg(6)); }
console.log(asserted(undefined), asserted((n: number) => n - 1));
function pick(on: boolean, f?: Typed, g?: Typed): number | undefined { return (on ? f : g)?.(arg(3)); }
console.log(pick(true), pick(false, undefined, (n) => n * 10), pick(true, (n) => n));
function either(f?: Typed, g?: Typed): number | undefined { return (f ?? g)?.(2); }
console.log(either(), either(undefined, (n) => n + 40));
function opts(on: boolean): ((a: number, b?: number) => string) | undefined { return on ? (a, b) => `${a}:${b}` : undefined; }
console.log(opts(false)?.(1), opts(true)?.(1), opts(true)?.(1, 2));
console.log(opts(false)?.(1).length, opts(true)?.(1, 2).length);
function erased(on: boolean): any { return on ? (n: number) => n + 100 : undefined; }
console.log(erased(false)?.(arg(8)), erased(true)?.(arg(9)));
const nums = [4];
console.log(make(false)?.(...(nums as [number])), make(true)?.(...(nums as [number])));
console.log(log.join(","));
function word(on: boolean): (() => string) | undefined { return on ? () => "w" : undefined; }
console.log(word(false)?.() ?? "dflt", word(true)?.() ?? "dflt");
word(false)?.();
class Host { hook?: Typed; get(): Typed | undefined { return this.hook; } }
const h = new Host(); console.log(h.get()?.(1), h.hook?.(1)); h.hook = (n) => n + 0.5; console.log(h.get()?.(1), h.hook?.(1));
function guarded(on: boolean): string {
  try {
    const thrower = (): ((n: number) => number) | undefined => on ? (n) => { if (n > 0) throw new Error("no " + n); return n; } : undefined;
    return `got ${thrower()?.(1)}`;
  } catch (error) {
    return (error as Error).message;
  }
}
console.log(guarded(false), guarded(true));
