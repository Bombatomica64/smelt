// A typed array that grows while it is walked as an `unknown`: the walk reaches the new items.
const nums: number[] = [3, 1, 2];
function grow(b: unknown): number {
  let seen = 0;
  for (const _ of b as Iterable<unknown>) {
    seen++;
    if (seen < 3) nums.push(1);
  }
  return seen;
}
console.log(grow(nums), nums);
