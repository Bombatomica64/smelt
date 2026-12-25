const store: any = { xs: [1], deep: { ys: ['a'] } };
function give() { return store.xs; }
function deep() { return store.deep; }
give().push(2);
deep().ys.push('b');
store.xs.push(3);
console.log(store.xs.length, give().length, deep().ys.length, store.deep === deep(), give() === store.xs);
