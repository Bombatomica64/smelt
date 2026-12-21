let level: number;
export function setLevel(n: number): void { level = n; }
export function getLevel(): number { return level; }
setLevel(3);
console.log(getLevel());
