function cut(value: unknown): void {
  if (Array.isArray(value)) value.splice(0, 1);
}
const nums: number[] = [3, 1, 2];
cut(nums);
console.log(nums);
