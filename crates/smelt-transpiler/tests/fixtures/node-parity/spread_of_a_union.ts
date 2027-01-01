const j: number | { [k: string]: number } = { a: 1 };
console.log(JSON.stringify({ ...j, b: 2 }));
const k: number | { [k: string]: number } = Math.abs(1) > 0 ? { a: 1 } : 2;
const m: { [k: string]: number } = { ...(k as { [k: string]: number }), b: 2 };
console.log(JSON.stringify(m));
const n: { [k: string]: number | undefined } = typeof k === "number" ? {} : { ...k, c: undefined };
console.log(Object.keys(n));
