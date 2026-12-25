// `==` between a record a function was made into and a function, either absent.
interface Named { name: string; length: number }
type Step = (x: number) => number;
const step: Step = (x) => x + 1;
function records(a: Named | null, b: Step | undefined): void { console.log(a == b, a != b, a === b); }
records(null, undefined);
records(step, step);
records({ name: "step", length: 1 }, step);
