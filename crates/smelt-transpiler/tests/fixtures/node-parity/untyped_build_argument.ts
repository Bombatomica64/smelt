export {};
type Plain = { size: number };
const late: any = { value: 1, size: 2 };
function read(p: Plain): number { late.size = 5; return p.size; }
console.log(read(late));
