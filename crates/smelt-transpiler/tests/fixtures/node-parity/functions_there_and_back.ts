// A function that crosses to an untyped value and comes back is one function.
type Add = (a: number, b?: number) => number;

const add: Add = (a, b = 10) => a + b;
const list = (first: string, ...rest: number[]): string => first + rest.join("+") + rest.length;
function named(this: any, tag: string): string { return tag + ":" + (this === undefined ? "none" : this.id); }
const fails = (text: string): number => { throw new TypeError("no " + text); };
const later = async (n: number): Promise<number> => { if (n < 0) throw new Error("negative"); return n * 2; };
const plain: any = function untyped(a: any, b: any) { return [a, b, arguments.length]; };

function through(value: any): any { return value; }
const caught = (run: () => unknown): string => { try { return String(run()); } catch (error) { return (error as Error).name + "/" + (error as Error).message; } };

// Identity, both ways and through a second trip.
const back = through(add) as Add;
const again = through(back) as (a: number) => number;
console.log(back === add, through(again) === through(add), (again as unknown) === (add as unknown));
console.log(new Set<unknown>([add, back, again, through(add)]).size);

// `length` and `name`.
console.log(add.length, through(add).length, back.length, through(again).length, through(list).length, through(later).length, through(named).length);
console.log(through(add).name, through(back).name, through(named).name, plain.name, (plain as (a: number) => unknown).name);

// Properties set on either side.
const labelled = through(add);
labelled.label = "sum";
console.log(through(back).label, (through(add) as any).label, Object.keys(labelled));

// Optional and rest parameters, more and fewer arguments than the type has.
console.log(back(1), back(1, 2), again(5), through(again)(5, 6), through(add)());
const spread = through(list) as (first: string, ...rest: number[]) => string;
console.log(spread("s"), spread("s", 1), spread("s", 1, 2, 3), through(spread)("t", 4, 5));
console.log((plain as (a: number) => unknown)(1), (plain as (a: number, b: string) => unknown)(1, "x"), (plain as () => unknown)());

// `this` through the untyped value and an object that holds it.
const holder: any = { id: 7, named: through(named) };
console.log(holder.named("held"), (through(named) as any).call({ id: 8 }, "call"), (through(named) as any).bind({ id: 9 })("bound"));

// What a function throws, and a value that is none.
const failing = through(fails) as (text: string) => number;
console.log(caught(() => failing("way")), caught(() => through(failing)("back")));
const none = through(5) as (a: number) => number;
console.log(caught(() => none(1)).split("/")[0]);
const maybe = through(undefined) as ((a: number) => number) | undefined;
console.log(maybe?.(1), maybe === undefined);

// A callable object, its properties, and the function it holds.
const counter = Object.assign((step: number) => step + counter.total, { total: 40 });
const seen = through(counter) as { (step: number): number; total: number };
const onlyCall = through(counter) as (step: number) => number;
console.log(seen(1), onlyCall(2), seen.total, through(counter).total, through(counter)(3));

// Functions in records, lists and maps.
interface Tool { name: string; run: Add; check?: (n: number) => boolean }
const tool: Tool = { name: "t", run: add, check: (n) => n > 1 };
const erasedTool: any = tool;
const sameTool = erasedTool as Tool;
console.log(erasedTool.run === add, erasedTool.run.length, erasedTool.check.length, sameTool.run === add, sameTool.check!(2), erasedTool.run(3));
const run = erasedTool.run as Add;
console.log(run === tool.run, run(1, 1));
const table: any = { a: add, b: list };
const typedTable = table as Record<string, (...given: any[]) => any>;
console.log(typedTable.a === typedTable.a, typedTable.a(2), typedTable.b("r", 1), typedTable.a.length, typedTable.b.length);
const many = through([add, again]) as Add[];
console.log(many.map((one) => one(1)), many[0] === many[1], many.indexOf(add));

// A function that takes and gives functions.
const compose = (f: (n: number) => number, g: (n: number) => number) => (n: number) => g(f(n));
const composed = through(compose) as (f: any, g: any) => (n: number) => number;
console.log(composed((n: number) => n + 1, through(add))(1), composed(add, add)(1), composed.length);

// Calls written with captured variables in the adapter's place.
const outer = [100];
const makers = [1, 2].map((n) => through((m: number) => n * m + outer[0]) as (m: number) => number);
outer[0] = 200;
console.log(makers.map((make) => make(3)));

const timed = through((text: string) => { console.log("timer", text); });
setTimeout(timed, 1, "given");
Promise.resolve(3).then(through((n: number) => n + 1)).then((n) => console.log("then", n));
Promise.reject(new Error("late")).catch(through((error: Error) => "caught " + error.message)).then((text) => console.log(text));
const asyncBack = through(later) as (n: number) => Promise<number>;
asyncBack(4).then((n) => console.log("async", n, asyncBack === later));
asyncBack(-1).catch((error) => console.log("async", error.message));
