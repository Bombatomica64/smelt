type Give = () => any;
const store: any = { xs: [1] };
const f: any = { gives: [() => store.xs] };
const give = f.gives[0] as Give;
give().push(2);
console.log(store.xs.length);
