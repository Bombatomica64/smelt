// `typeof` of a value of the type `Function`.
function kind(value: Function): string { return typeof value; }
function maybe(value: Function | string): string { return typeof value === "function" ? "f" : typeof value; }
console.log(kind((n: number) => n), kind(kind), maybe(kind), maybe("a"));
export {};
