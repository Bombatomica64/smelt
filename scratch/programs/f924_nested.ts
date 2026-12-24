const nested = (a: number): string => {
  const one = (b: number): string => {
    const two = (c: number): string => {
      const three = (d: number): string => { a++; b += 10; c += 100; return `${a} ${b} ${c} ${d}`; };
      const first = three(0);
      a++;
      b++;
      c++;
      return `${first} | ${three(1)}`;
    };
    a++;
    const got = two(b);
    return `${got} | ${a} ${b}`;
  };
  return `${one(a)} | ${a}`;
};
console.log(nested(1));
