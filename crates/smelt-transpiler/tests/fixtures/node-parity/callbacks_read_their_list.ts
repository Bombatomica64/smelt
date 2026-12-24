// Callbacks that cannot reach the list they are called over: the walk may keep
// the list borrowed, as a loop over a slice does in Rust.
function double(xs: number[]): number[] {
  return xs.map((x) => x * 2);
}
function positive(xs: number[]): number[] {
  return xs.filter((x) => x > 0);
}
function total(xs: number[]): number {
  return xs.reduce((sum, x) => sum + x, 0);
}
function firstOver(xs: number[], limit: number): number | undefined {
  return xs.find((x) => x > limit);
}
function anyOver(xs: number[], limit: number): boolean {
  return xs.some((x) => x > limit);
}
function collect(xs: number[]): number[] {
  const out: number[] = [];
  xs.forEach((x) => {
    out.push(x);
  });
  return out;
}
function sums(xs: number[]): number[] {
  const seen: number[] = [];
  return xs.map((x) => {
    seen.push(x);
    return seen.length;
  });
}
const numbers = [3, -1, 4];
console.log(double(numbers).join(), positive(numbers).join(), total(numbers));
console.log(firstOver(numbers, 3), anyOver(numbers, 9), collect(numbers).join(), sums(numbers).join());
