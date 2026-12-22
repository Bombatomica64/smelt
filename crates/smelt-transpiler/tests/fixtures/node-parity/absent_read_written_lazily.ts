let cache: Record<string, number>;
function ensure(): Record<string, number> {
  if (cache === undefined) { cache = { a: 1 }; }
  return cache;
}
console.log(ensure().a);
let count: number;
function setup(n: number): void { count = n; }
function twice(n: number): number { return n * 2; }
function run(): number { return twice(count); }
setup(4);
console.log(run());
