const store: any = { xs: [1] };
const f: any = { give: () => store.xs };
function g() { return f.give(); }
g().push(2);
f.give().push(3);
console.log(store.xs.length, g() === f.give(), g() === store.xs);
