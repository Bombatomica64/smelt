export {};
type Plain = { size: number };
const late: any = { value: 1, size: 2 };
const ps: Plain[] = [late];
console.log(JSON.stringify(ps));
