// A record written at a key that was `any`, or is read where it is used, owns what it was given there.
interface Shape { width: number; height: number }
interface Inline { a: number; b: number }
const names: string[] = JSON.parse('["extra","b"]');
const inline: Inline = { a: 1, b: 2 };
inline[names[0] as any as keyof Inline] = 3;
console.log(Object.keys(inline), JSON.stringify(inline), inline[names[0] as any as keyof Inline], inline[names[1] as keyof Inline]);
interface Loose { a: number; b: number }
const loose: Loose = { a: 1, b: 2 }; const anyKey: any = names[0];
function putLoose(target: Loose, key: any): void { target[key as keyof Loose] = 4; }
putLoose(loose, anyKey);
console.log(Object.keys(loose), loose[anyKey as keyof Loose]);
type Sides = "width" | "height";
function size(target: Shape, side: Sides, value: number): void { target[side] = value; }
interface Claimed extends Shape { depth?: number }
const claimed: Claimed = { width: 1, height: 2 };
size(claimed, names[0] as Sides, 9); size(claimed, "width", 5);
console.log(Object.keys(claimed), JSON.stringify(claimed));
