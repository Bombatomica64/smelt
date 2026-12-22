type Step = (n: number) => number;

function double(n: number): number {
  return n * 2;
}

function checked(n: number): number {
  if (n < 0) {
    throw new Error("negative");
  }
  return n;
}

function pick(flag: boolean): Step | undefined {
  return flag ? checked : undefined;
}

function shown(label: string, show: ((text: string) => string) | null): string {
  return show === null ? label : show(label);
}

function run(step: Step, n: number): number {
  return step === undefined ? -1 : step(n);
}

const held = pick(true);
console.log(held === undefined, held !== undefined, pick(false) === undefined);
console.log(run(double, 4), run(checked, 5));
console.log(shown("a", null), shown("b", (text) => `${text}!`));
