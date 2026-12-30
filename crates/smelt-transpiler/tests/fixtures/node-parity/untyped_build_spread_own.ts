export {};
type Plain = { size: number };
const raw: any = { value: 1, size: 2 };
const p: Plain = raw;
const s: Plain = { ...p };
raw.value = 9;
raw.size = 3;
s.size = 4;
console.log(JSON.stringify(p), JSON.stringify(s), p === raw, (s as unknown) === raw);
