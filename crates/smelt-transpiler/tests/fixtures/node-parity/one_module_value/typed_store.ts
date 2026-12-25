const store = { xs: [1] };
const holder = { give: () => store.xs };
const again = [() => store];
function read() { return holder.give().length + again[0]().xs.length; }
holder.give().push(2);
again[0]().xs.push(3);
console.log(store.xs.length, read());
