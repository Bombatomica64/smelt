// Counters whose guard reads the value the same block just stepped.

function sumDown(xs: number[]): number {
  let i = 3;
  let s = 0;
  do {
    i--;
    s += xs[i] ?? 100;
  } while (i >= 0);
  return s;
}

function sumDownGuarded(xs: number[]): number {
  let i = 3;
  let s = 0;
  do {
    i--;
    if (i < xs.length) {
      s += xs[i] ?? 100;
    }
  } while (i >= 0);
  return s;
}

function stepTwo(): string {
  let n = 5;
  let c = 0;
  do {
    n -= 2;
    c++;
  } while (n > 0);
  return `${n} ${c}`;
}

function breakBelowZero(): number {
  let k = 3;
  while (true) {
    k -= 1;
    if (k < 0) break;
  }
  return k;
}

function returnBelowZero(): number {
  let k = 10;
  while (true) {
    k -= 4;
    if (k <= 0) return k;
  }
}

function searchDown(xs: number[]): number {
  let hi = 5;
  let c = 0;
  do {
    hi = hi - 1;
    c++;
  } while (hi >= 0 && xs[hi] !== 7);
  return hi * 10 + c;
}

function stepUpThenDown(xs: number[]): number {
  let i = 0;
  let k = 0;
  i++;
  if (i < 2) {
    k = k - 1;
  }
  return (xs[k] ?? 100) + k;
}

function notANumber(): number {
  let x = 1;
  for (let r = 0; r < 1100; r++) x = x + x;
  const n = x - x;
  let k = 0;
  if (!(n < 5)) {
    if (!(n >= 5)) {
      k = k - 1;
    }
  }
  return k;
}

function notANumberIsUnequal(): number {
  let x = 1;
  for (let r = 0; r < 1100; r++) x = x + x;
  const n = x - x;
  let k = 0;
  if (n !== n) {
    k = k - 1;
  }
  return k;
}

console.log(sumDown([1, 2, 3]), sumDownGuarded([1, 2, 3]));
console.log(stepTwo(), breakBelowZero(), returnBelowZero());
console.log(searchDown([1, 2, 3]), searchDown([1, 7, 3]));
console.log(stepUpThenDown([1, 2]));
console.log(notANumber(), notANumberIsUnequal());
