export {};
type Plain = { size: number };
const late: any = { value: 1, size: 2 };
const p: Plain = late;
const q: Plain = { ...p };
console.log(JSON.stringify(q));
