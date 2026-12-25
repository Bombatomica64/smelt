const store: any = { xs: [1] };
const f: any = { gives: [() => store.xs] };
function n() { return f.gives.length; }
f.gives[0]().push(2);
console.log(store.xs.length, n());
