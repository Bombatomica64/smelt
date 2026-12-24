const it = new Set([1, 2]).values();
const r = it.next();
if (!r.done) console.log(r.value - 1);
