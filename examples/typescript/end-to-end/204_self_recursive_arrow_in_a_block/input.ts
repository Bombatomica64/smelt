// A `const` arrow that calls itself, declared inside a loop body or a block.
//
// The arrow names its own binding from its body, and that binding does not
// exist yet while the arrow is lowered. At function-body level the binding is
// reserved before the statement; in a nested block it was not, so the
// self-reference fell through to the unresolved-global fallback and every
// recursive call answered `NaN`. Each iteration's arrow must also see its own
// iteration's binding (`i`), and one kept past its iteration must still run.

function countdowns(): number[] {
  const out: number[] = [];
  for (let i = 0; i < 3; i++) {
    const down = (x: number): number => (x <= 0 ? i : down(x - 1));
    out.push(down(4));
  }
  return out;
}

function kept(): Array<(x: number) => number> {
  const fns: Array<(x: number) => number> = [];
  for (let i = 1; i <= 2; i++) {
    const sum = (x: number): number => (x <= 0 ? 0 : i + sum(x - 1));
    fns.push(sum);
  }
  return fns;
}

function inBlock(flag: boolean): number {
  if (flag) {
    const fact = (n: number): number => (n <= 1 ? 1 : n * fact(n - 1));
    return fact(5);
  }
  return -1;
}

console.log(countdowns().join(","));
console.log(kept().map((f) => f(3)).join(","));
console.log(inBlock(true), inBlock(false));
