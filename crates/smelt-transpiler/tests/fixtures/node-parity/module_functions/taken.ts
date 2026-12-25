// Functions destructured out of an object and an array.
const table = { add: (a: number, b: number) => a + b, name: "t", nested: { twice: (n: number) => n * 2 } };
const { add, name, nested: { twice } } = table;
const [first, second] = [(n: number) => n + 1, (n: number) => n + 2];
function useAll(): string { return `${add(1, 2)} ${name} ${twice(4)} ${first(1)} ${second(1)}`; }
console.log(useAll());
const { add: plus, ...others } = table;
function useRest(): string { return `${plus(2, 2)} ${others.name}`; }
console.log(useRest());
export {};
// The error names the call as it is written.
const kept: any = {};
function callMissing(): unknown { return kept.missing(1); }
try { callMissing(); } catch (error) { console.log((error as Error).message); }
