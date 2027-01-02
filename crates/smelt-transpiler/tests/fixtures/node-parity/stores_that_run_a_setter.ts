// Stores that run a setter, or throw where there is only a getter, and getters that only
// answer a field, beside reads of what they could change.
let count = 0;
class Meter { #n = 0; get plain(): number { return this.#n; } set both(n: number) { count += n; this.#n = n; } get both(): number { return this.#n; } }
const meter: any = new Meter();
const view: Record<string, any> = meter;
function put(target: Record<string, any>, key: string, value: number): string { return [count, (target[key] = value), count].join(); }
console.log(put(view, "both", 3), put({}, "both", 4), meter.plain);
const xs = [1, 2, 3];
const cutter: Record<string, any> = { set cut(n: number) { xs.length = n; } };
function each(target: Record<string, any>, key: string): string { let out = ""; for (let i = 0; i < xs.length; i++) { const x = xs[i]; target[key] = 1; out += x + ","; } return out; }
console.log(each({}, "cut"), each(cutter, "cut"), xs.length);
const only: any = { get fixed(): number { count += 10; return 1; } };
function attempt(target: any, key: string): string { const before = count; try { target[key] = 2; return "stored " + before + count; } catch (e) { return (e as Error).constructor.name + before + count; } }
console.log(attempt(only, "fixed"), attempt(meter, "plain"), attempt({}, "fixed"));
class Lazy { items = [1, 2]; get first(): number { this.items.push(9); return this.items[0]; } get kept(): number[] { return this.items; } }
function read(l: Lazy): number[] { return [l.items.length, l.first, l.items.length, l.kept.length]; }
console.log(read(new Lazy()).join());
export {};
