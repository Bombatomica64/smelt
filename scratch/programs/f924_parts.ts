const parts = ({ n }: { n: number }, [m]: number[], ...rest: number[]): string => {
  const h = (x: number): string => `${n} ${m} ${rest.join()} ${x}`;
  n += 1;
  m = 7;
  rest = [9];
  return h(0);
};
console.log(parts({ n: 1 }, [2], 3, 4));
