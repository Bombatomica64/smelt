const skipped = (a: number): string => {
  const none = (): string => {
    a++;
    const f = (b: number): string => {
      const g = (): string => { a += 1; b += 10; return `${a} ${b}`; };
      b++;
      return g() + ' ' + g();
    };
    return f(100);
  };
  return none() + ' ' + a;
};

console.log(skipped(1));
