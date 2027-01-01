// A static field stands in front of the accessor of the class it extends.
function base(n: number) { return class Base { static get label(): string { return "base" + n; } static set label(v: string) {} v = n; }; }
function sub(n: number) { return class Sub extends base(n) { static override label = "sub" + n; }; }
const held: any = sub(1);
console.log(held.label);
held.label = "x";
console.log(held.label, sub(2).label);
function deeper(n: number) { return class Deep extends sub(n) { static deep = 1; }; }
const Deep = deeper(3);
console.log(Deep.label, base(4).label);
Deep.label = "own";
console.log(Deep.label, (Deep as any).label);
