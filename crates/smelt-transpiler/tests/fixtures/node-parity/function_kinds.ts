async function load(): Promise<number> { return 1; }
function* count(): Generator<number> { yield 1; }
async function* later(): AsyncGenerator<number> { yield 1; }
function plain(): number { return 1; }
const arrow = async (): Promise<void> => {};
const anon: (() => Promise<void>)[] = [async () => {}];
console.log(load, count, later, plain, arrow);
console.log(anon);
console.log({ load, count, plain });
const u: unknown = load;
console.log(u, [arrow, plain]);
const kept = plain;
console.log(kept, `${typeof load}`);
