const c = new AbortController();
console.log(c.signal); console.log(c); c.abort("x"); console.log([c.signal]);
console.log("aborted" in c.signal, "signal" in c);
const { signal } = c; console.log(signal.aborted);
const { aborted } = signal; console.log(aborted);
function f(s: AbortSignal | string): string { return typeof s === "string" ? s : String(s.aborted); }
console.log(f("a"), f(signal));
const stop = c.abort.bind(c); stop(); const g = () => c.abort(); g();
