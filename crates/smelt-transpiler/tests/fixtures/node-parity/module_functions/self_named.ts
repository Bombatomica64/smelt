// Function expressions that call themselves by their own name and read the
// function around them.
export {};
type Compare = (a: number, key: string) => boolean;
function walk(n: number, compare: Compare): string {
  return n <= 0 ? "end" : `${compare(n, "k")} ${walk(n - 1, compare)}`;
}
function start(limit: number): string {
  let calls = 0;
  const text = walk(3, function above(a, key): boolean {
    calls += 1;
    if (a > 100) return walk(1, above) === "";
    return a > limit && (a < 3 || above(a - 1, key));
  });
  return `${text} ${calls}`;
}
console.log(start(1), start(2));
function local(step: number): number {
  function down(n: number): number { return n <= 0 ? step : down(n - step) + 1; }
  const f = function again(n: number): number { return n <= 0 ? step : again(n - step) + 1; };
  return down(5) * 100 + f(7);
}
console.log(local(1), local(2));
const twice = (k: number) => [1, 2].map(function fact(n): number { return n <= 1 ? k : n * fact(n - 1); });
console.log(twice(3));
// returned, so it outlives the call that made it
function counting(limit: number): (n: number) => number {
  return function again(n: number): number { return n >= limit ? n : again(n + 1); };
}
const five = counting(5), nine = counting(9);
console.log(five(1), nine(1), five(7));
// passed on by its own body, and throwing out of the recursion
function apply(f: (n: number) => number, n: number): number { return f(n); }
function guarded(floor: number): string {
  try {
    const down = function sink(n: number): number {
      if (n < floor) throw new Error(`below ${floor}`);
      return n === 0 ? 0 : apply(sink, n - 1);
    };
    return `${down(3)}`;
  } catch (error) { return (error as Error).message; }
}
console.log(guarded(0), guarded(2));
// the name is the function's own: an outer binding of that name is untouched
function shadow(step: number): string {
  const inner = 10;
  const sums = [1, 2, 3].map(function inner(n): number { return n <= 0 ? step : n + inner(n - 1); });
  return `${inner} ${sums.join(",")}`;
}
console.log(shadow(1), shadow(5));
// async, with a default and a rest parameter
export async function later(base: number): Promise<number> {
  const run = async function climb(n: number, by = 2, ...more: number[]): Promise<number> {
    await null;
    return n > 6 ? n + base + more.length : await climb(n + by, by, ...more, n);
  };
  return run(1);
}
