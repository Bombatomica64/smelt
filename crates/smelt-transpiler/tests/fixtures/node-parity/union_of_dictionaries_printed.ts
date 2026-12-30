export {};
function pick(plain: boolean): Record<string, number> | Record<string | symbol, number> {
  const one: Record<string, number> = { a: 1 };
  const two: Record<string | symbol, number> = { b: 2 };
  return plain ? one : two;
}
console.log(pick(true), pick(false));
