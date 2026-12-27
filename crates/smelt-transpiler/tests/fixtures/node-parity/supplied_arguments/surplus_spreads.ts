const f0 = (): string => "zero";
const f1 = (a: number): string => "one" + a;
const xs = [1, 2, 3];
console.log((f1 as any)(...xs), (f0 as any)(...xs));
export {};
