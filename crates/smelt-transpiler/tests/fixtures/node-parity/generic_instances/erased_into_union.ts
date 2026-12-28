function either<T>(a: T, b: T): T { return a ?? b; }
function known<T>(x: T | number): T | number { return either<any>(x, 9); }
console.log(known<string | null>(null), known<string | null>("k"), known<boolean | undefined>(undefined), known<boolean>(false));
function kept<T>(x: T | number): T | number { return either<T | number>(x, 9); }
console.log(kept<any>(false) as boolean | number, kept<any>("s") as string | number, kept<any>(null) as string | null);
const b: boolean | number = kept<any>(false); console.log(b);
