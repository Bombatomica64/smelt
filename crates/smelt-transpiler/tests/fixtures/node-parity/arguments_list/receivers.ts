function v(this: any, a?: number): string {
  return typeof a + arguments.length;
}
console.log(v(), v.call(1), v.apply(1, [2]), v.length);
export {};
