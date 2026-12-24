// A pattern is assigned to where a loop starts and where it is tested.
let a = 0;
let b = 0;
for ([a, b] = [5, 8]; a < b; [a, b] = [a + 1, b]) console.log(a, b);
const o = { low: 0, high: 0 };
for ({ low: o.low, high: o.high = 2 } = { low: 0, high: undefined } as { low: number; high?: number }; o.low < o.high; o.low++) {
  console.log(o.low, o.high);
}

// The value of the assignment is the array, which is never `null`.
let turn = 0;
while (([a, b] = [turn, turn + 1]) !== null) if (++turn > 2) break;
console.log(a, b);
