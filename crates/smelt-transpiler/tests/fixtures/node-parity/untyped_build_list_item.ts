export {};
type Plain = { size: number };
const late: any = { value: 1, size: 2 };
const ps: Plain[] = [late];
late.size = 5;
console.log(ps[0]?.size);
