// What a parameter's default and its pattern read from the function around.
function f(a: number, n: number, words: string[]): string {
  function pick(k = n, w = words[0], both = k + a, late = () => n + k): string { n += 1; return `${k} ${w} ${both} ${late()}`; }
  const arrow = (k = n, w = words) => `${k} ${w.length}`;
  function named(x: number, { y = a, z = n }: { y?: number; z?: number } = {}): number { return x + y * 10 + z * 100; }
  return [pick(), pick(7), pick(undefined, "own"), arrow(), arrow(3), named(1), named(1, { z: 0 })].join("|");
}
console.log(f(1, 2, ["x", "y"]));
function g() { let made = 0; const next = () => ++made; function pick(k = next()): number { return k; } return [pick(), pick(9), pick(), made].join(); }
console.log(g());
function h(a: number, n: number): string {
  const arrow = (x: number, { y = a, z = n }: { y?: number; z?: number } = {}): number => x + y * 10 + z * 100;
  const written = function (x: number, { y = a, z = n }: { y?: number; z?: number } = {}): number { return x + y * 10 + z * 100; };
  const list = ([p = a, q = n]: number[]): number => p + q;
  return [arrow(1), arrow(1, { z: 0 }), written(1), written(1, { z: 0 }), list([]), list([5])].join("|");
}
console.log(h(1, 2));
function beside(n: number) { class Local { n = n; } function pick(k = n): number { return k; } return pick() + pick(5) + new Local().n; }
console.log(beside(1), beside(2));
