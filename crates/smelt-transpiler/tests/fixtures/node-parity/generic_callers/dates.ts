function bump<D extends Date>(date: D): D { date.setDate(date.getDate() + 1); return date; }
function year<D extends Date>(date: D): number { return date.getFullYear(); }
function invalid<D extends Date>(date: D): boolean { return Number.isNaN(date.getTime()); }
const plain = new Date(2024, 1, 28, 12);
const wild: any = new Date(2024, 1, 28, 12);
const box: any = { when: plain };
console.log(bump(plain) === plain, plain.getDate(), year(plain), invalid(plain));
console.log(bump(wild) === wild, wild.getDate(), wild.getTime() === plain.getTime(), year(wild));
const again: Date = wild;
console.log(again.getDate(), bump(again).getDate(), wild.getDate(), bump(box.when).getDate(), plain.getDate(), box.when.getDate());
console.log(invalid(new Date(NaN)), invalid(JSON.parse("{}").x ?? new Date(NaN)));
