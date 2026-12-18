export let count = 1;
// A copy of `count` as it is now, not a second name of the binding.
export default count;
export const snapshot = count;

export function bump(): void {
  count++;
}
