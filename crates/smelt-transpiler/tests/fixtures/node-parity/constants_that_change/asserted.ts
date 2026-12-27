// The same for an assertion, a default export, a second name and a namespace.
export const mixed: unknown[] = [1, 2, 3];
export const words = ['a', 'b'] as unknown[];
export const typed: readonly unknown[] = [1, 2];
export let counts: unknown[] = [1];
const inner: unknown[] = [5];
export { inner };
export const same = inner;
export default mixed;
