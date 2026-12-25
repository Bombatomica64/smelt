// A function called through an optional chain that reads it by index or key: the
// whole chain, arguments included, is skipped when its start is absent.
export {};
type Fn = (n: number) => number;
let calls = 0;
function next(): number { calls += 1; return calls; }
function pairs(pair?: [string, Fn]): number | undefined { return pair?.[1](next()); }
function table(held?: { row: [Fn, string] }): string { return `${held?.row[0](next())} ${held?.row[1].length}`; }
function objects(held: { pair: [string, Fn] } | null): number | undefined { return held?.pair[1](next()); }
console.log(pairs(), calls, pairs(["twice", (n) => n * 2]), calls);
console.log(table(), calls, table({ row: [(n) => n + 10, "ab"] }), calls);
console.log(objects(null), calls, objects({ pair: ["x", (n) => -n] }), calls);
function thrown(pair?: [string, Fn]): string { try { return String(pair?.[1](0)); } catch (error) { return (error as Error).message; } }
console.log(thrown(), thrown(["bad", () => { throw new Error("refused"); }]));
function listed(fns?: Fn[]): number | undefined { return fns?.[0](next()); }
console.log(listed(), calls, listed([(n) => n * 100]), calls);
interface Table { fns?: Fn[]; by?: Record<string, Fn>; rows?: Fn[][] }
function held(t: Table, key: string): string { return [t.fns?.[1](next()), t.by?.[key](next()), t.by?.["b"](next()), t.rows?.[0][0](next())].join("|"); }
console.log(held({}, "a"), calls);
console.log(held({ fns: [(n) => n, (n) => n + 0.5], by: { a: (n) => n * 2, b: (n) => n * 3 }, rows: [[(n) => -n]] }, "a"), calls);
class Bus {
  handlers?: ((text: string) => string)[];
  emit(text: string): string { return this.handlers?.[0](text) ?? "nobody"; }
}
const bus = new Bus();
console.log(bus.emit("x"));
bus.handlers = [(text) => text.toUpperCase()];
console.log(bus.emit("x"));
function twice(fns?: Fn[]): number | undefined { return fns?.[0]?.(next()); }
console.log(twice(), twice([]), twice([(n) => n]) === calls);
function added(fns?: Fn[]): number { return (fns?.[0](1) ?? 0) + 1; }
console.log(added(), added([(n) => n + 4]));
function missing(t: Table): string { try { return String(t.by?.["none"](1)); } catch (error) { return `${error instanceof TypeError} ${(error as Error).message}`; } }
console.log(missing({}), missing({ by: {} }));
function missingKey(t: Table, key: string): string { try { return String(t.by?.[key](1)); } catch (error) { return (error as Error).message; } }
console.log(missingKey({}, "z"), missingKey({ by: {} }, "z"));
