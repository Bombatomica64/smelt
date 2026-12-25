// A list whose elements are containers of functions, handed to a generic function
// that keeps its type parameter erased, next to containers a generic body shares:
// every container stays the caller's object, and every function keeps its identity.
type Handler = (n: number) => number;
interface Plan { name: string; steps?: Handler[] }
function keep<T>(items: T[]): () => number { void `${items.length}`; void `${items[0]}`; return () => items.length; }
function add<T>(items: T[], extra: T): number { void `${extra}`; items.push(extra); return items.length; }
function last<T>(items: T[]): T { void `${items[0]}`; return items[items.length - 1]!; }
function pass<T>(value: T, use: (v: unknown) => void): T { use(value); return value; }
const double: Handler = (n) => n * 2;
const triple: Handler = (n) => n * 3;
const groups: Handler[][] = [[double]];
const groupCount = keep(groups);
console.log(add(groups, [triple, double]), groupCount(), groups[1]![0] === triple, last(groups)[1]!(7), last(groups) === groups[1]);
last(groups).push(triple);
console.log(groups[1]!.length, groups[1]![2] === triple);
const tables: Map<string, Handler>[] = [new Map([["double", double]])];
const tableCount = keep(tables);
console.log(add(tables, new Map([["triple", triple]])), tableCount(), last(tables).get("triple") === triple, last(tables).get("triple")?.(2));
last(tables).set("double", double);
console.log(tables[1]!.size, tables[1]!.get("double") === double);
const plans: Plan[] = [{ name: "a", steps: [double] }];
console.log(add(plans, { name: "b" }), plans[1]!.steps === undefined, last(plans).name);
last(plans).steps = [triple];
console.log(plans[1]!.steps?.[0] === triple, plans[0]!.steps?.[0]!(4));
const numbers: number[] = [1];
const names = new Map<string, number>([["a", 1]]);
const chosen = new Set<number>([1]);
pass(numbers, (v) => { (v as number[]).push(2); });
pass(names, (v) => { (v as Map<string, number>).set("b", 2); });
pass(chosen, (v) => { (v as Set<number>).add(2); });
console.log(numbers.join(), names.get("b"), chosen.has(2), pass(numbers, () => {}) === numbers, pass(names, () => {}) === names);
export {};
