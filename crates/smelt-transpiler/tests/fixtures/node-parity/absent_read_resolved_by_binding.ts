// The parameter `f` of `g` is not the module function `f`: calling it does
// not run `f`'s read of `x`, so the call before `x = 5` is not refused.
let x: number;
function f(): number { return x; }
function g(f: () => number): number { return f(); }
console.log(g(() => 1));
x = 5;
console.log(f());
