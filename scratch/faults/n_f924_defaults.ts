const defaults = (a: number, b = a + 1): string => {
  const h = (x: number): string => `${a} ${b} ${x}`;
  a = 10;
  b = 20;
  return h(0);
};
console.log(defaults(1));
