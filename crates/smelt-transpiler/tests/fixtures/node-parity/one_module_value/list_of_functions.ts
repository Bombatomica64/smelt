type Give = () => any;
const store: any = { xs: [1] };
const f: any = { gives: [() => store.xs] };
const l = f.gives as Give[];
l[0]().push(2);
console.log(store.xs.length);
