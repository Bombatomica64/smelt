export {};
type Plain = { size: number };
type Wide = { size: number; value?: number; name: string };
const raw: any = { value: 1, size: 2, z: true };
const p: Plain = raw;
const q: Wide = { ...p, name: "n" };
q.size = 8;
console.log(JSON.stringify(q), q.value, p.size);
