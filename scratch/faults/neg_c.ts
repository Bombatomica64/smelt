const it = new Set([1n, 2n]).values();
const r = it.next();
if (!r.done) console.log(-r.value, ~r.value);
