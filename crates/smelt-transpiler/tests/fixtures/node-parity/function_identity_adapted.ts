function checked(n: number): number {
    if (n < 0) {
        throw new Error("negative");
    }
    return n;
}

function double(n: number): number {
    return n * 2;
}

function has(steps: ((n: number) => number)[], step: (n: number) => number): boolean {
    return steps.includes(step);
}

const steps: ((n: number) => number)[] = [];
steps.push(checked);
steps.push(double);
console.log(steps[0] === checked, steps.includes(checked), steps.indexOf(checked), has(steps, checked), has(steps, double));
const held: ((n: number) => number) | undefined = steps[1];
console.log(held === double, held === checked);
