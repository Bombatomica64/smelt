type Opts = { deep?: boolean };
function cl(v: number[]): string;
function cl(v: number[], o: Opts | undefined): string;
function cl(v: number[], sep: string, o?: Opts): string;
function cl(v: number[], a?: string | Opts, o?: Opts): string {
  return `${v.length} ${typeof a} ${typeof o} ${arguments.length}`;
}
console.log(cl([1]));
console.log(cl([1], undefined));
console.log(cl([1], { deep: true }));
console.log(cl([1], "s"));
console.log(cl([1], "s", undefined));
function sum<T>(d: readonly T[], fn?: (x: T, i: number) => number): number;
function sum(...args: any[]): number {
  const [d, fn] = args;
  return d.length + args.length * 100 + (fn === undefined ? 1000 : fn(d[0], 0));
}
console.log(
  sum([1, 2]),
  sum([1, 2], undefined),
  sum([1, 2], (x) => x),
);
const st = { cl, sum };
console.log(st.cl([1]), st.sum([3]), st.sum([3], undefined));
export {};
