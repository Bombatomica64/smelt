export {};
type Plain = { size: number };
const late: any = { value: 1, size: 2 };
const p: Plain = late;
p.size = 6;
console.log(late.size);
