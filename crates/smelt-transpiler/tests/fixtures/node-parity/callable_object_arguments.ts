// A function with a member of its own keeps it where only a function is asked for.
type Single<F> = F & { readonly single: true };
type AnyFn = (...args: never) => unknown;
const toSingle = <F extends AnyFn>(fn: F): Single<F> => Object.assign(fn, { single: true as const });
function describe(name: string, fn?: (...args: any) => unknown): void {
  console.log(name, (fn as any)?.single, (fn as any)?.(4));
}
const double = (value: number): number => value * 2;
describe("inline", toSingle(double));
const kept = toSingle((value: number) => value + 1);
describe("kept", kept);
describe("plain", (value: number) => value);
interface Counter {
  (step: number): number;
  label: string;
}
const counter: Counter = Object.assign((step: number) => step + 10, { label: "ten" });
function label(fn: (...args: any) => unknown): void {
  console.log((fn as any).label, (fn as any)(1));
}
label(counter);
