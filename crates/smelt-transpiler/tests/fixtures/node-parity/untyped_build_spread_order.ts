export {};
type Plain = { size: number; tag?: string };
const raw: any = { value: 1, size: 2, more: [3] };
const p: Plain = raw;
const front: Plain = { tag: "t", ...p };
const back: Plain = { ...p, tag: "u" };
const over: Plain = { ...p, size: 9 };
console.log(JSON.stringify(front), JSON.stringify(back), JSON.stringify(over), Object.keys(over).join());
