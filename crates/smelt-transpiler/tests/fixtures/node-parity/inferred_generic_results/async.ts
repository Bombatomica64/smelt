// Generic functions with a promise, and a generator.
async function load<T>(value: T) {
  await null;
  return { value, done: true };
}
function wrap<T>(value: T) {
  return Promise.resolve({ value });
}
const r = await load("v");
console.log(r, (await wrap(3)).value + 1);
const rows = await Promise.all([1, 2].map((n) => load(n)));
console.log(rows, rows[0]!.value + 1);
function* each<T>(items: T[]) {
  for (const item of items) yield { item };
}
console.log([...each([1, 2])]);
export {};
