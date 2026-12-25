export {};
type Plain = { size: number; tag?: string };
const raw: any = { value: 1, size: 2, tag: "t" };
const p: Plain = raw;
delete raw.tag;
raw.late = 4;
const c = structuredClone(p);
const s: Plain = { ...p };
console.log(JSON.stringify(c), JSON.stringify(s), "tag" in s);
