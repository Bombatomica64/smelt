// `let` and `var` holding a function.
var annotated: (n: number) => number = (n) => n + 1;
let typed: (n: number) => number = (n) => n + 2;
function useTyped(): string { return `${annotated(1)} ${typed(1)}`; }
console.log(useTyped());
export {};
