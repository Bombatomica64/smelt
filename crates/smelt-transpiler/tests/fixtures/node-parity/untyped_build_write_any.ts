export {};
type Plain = { size: number };
const late: any = { value: 1, size: 2 };
const p: Plain = late;
late.size = 5;
console.log(p.size);
