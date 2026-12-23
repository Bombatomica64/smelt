// A callback selected at run time, used by several list operations.
const big = (n: number): boolean => n > 2; const odd = (n: number): boolean => n % 2 === 1;
function chosen(xs: number[], on: boolean): string {
  const test = on ? big : odd;
  return `${xs.some(test)}|${xs.every(test)}|${xs.find(test)}|${xs.findIndex(test)}|${xs.map(test).join()}|${xs.filter(test).join()}`;
}
console.log(chosen([1, 2, 3], true), chosen([1, 2, 3], false));
function given(xs: number[], test?: (n: number) => boolean): string {
  if (!test) { return "none"; }
  return `${xs.some(test)}|${xs.every(test)}|${xs.find(test)}|${xs.findIndex(test)}|${xs.map(test).join()}|${xs.filter(test).join()}`;
}
console.log(given([1, 2, 3]), given([1, 2, 3], big));
const byOrder = (a: number, b: number): number => a - b; const byReverse = (a: number, b: number): number => b - a;
function sorted(xs: number[], on: boolean): string { const by = on ? byOrder : byReverse; let sum = 0; const add = on ? (n: number): void => { sum += n; } : (n: number): void => { sum -= n; }; xs.forEach(add); xs.forEach(add); return [...xs].sort(by).join() + [...xs].sort(by).join() + sum; }
console.log(sorted([2, 1, 3], true), sorted([2, 1, 3], false));
function folded(xs: number[], on: boolean): string { const f = on ? (a: number, b: number): number => a + b : (a: number, b: number): number => a * b; const e = on ? (n: number): number[] => [n, n] : (n: number): number[] => [n]; return `${xs.reduce(f, 1)}|${xs.reduce(f, 2)}|${xs.flatMap(e).join()}|${xs.flatMap(e).length}`; }
console.log(folded([2, 3], true), folded([2, 3], false));
