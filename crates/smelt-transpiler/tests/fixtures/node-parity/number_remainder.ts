// `%` over every pair of awkward numbers, read where no prover knows them, and
// by divisors written as constants. `Object.is` tells `-0` from `0`.
const values: number[] = [
  0, 1, 2, 3, 7, 700, 48271, 2147483647, 9007199254740991, 9007199254740993, 9223372036854774784,
  9223372036854775808, 1e300, Number.MAX_VALUE, Number.MIN_VALUE, 0.1, 0.5, 1.5, 1e-7, Infinity, NaN,
];
const signed = values.flatMap((value) => [value, -value]);

function shown(value: number): string {
  return Object.is(value, -0) ? '-0' : String(value);
}

for (const dividend of signed) {
  console.log(shown(dividend), '%', signed.map((divisor) => shown(dividend % divisor)).join(' '));
}
for (const value of signed) {
  console.log(shown(value % 2), shown(value % 1), shown(value % -1), shown(value % 0), shown(value % -3), shown(value % 0.3));
}

class Random {
  private state: number;
  constructor(seed: number) { this.state = seed; }
  next(limit: number): number {
    this.state = (this.state * 48271) % 2147483647;
    return this.state % limit;
  }
}
const random = new Random(20261228);
console.log(random.next(10), random.next(0), random.next(1), random.next(-7), random.next(2.5));

const loose: any = '17';
const absent: number | null = values.length > 100 ? 1 : null;
console.log(loose % 5, 5 % loose, shown((absent as any) % 3));
let running = -9;
running %= 4;
console.log(shown(running), shown(-8 % 4), shown((running %= 1)));
