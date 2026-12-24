// An array type with items before its rest holds both kinds.
type Mixed = [{ a: number }, ...{ b: number }[]];
const mixed: Mixed = [{ a: 1 }, { b: 3 }, { b: 4 }];
console.log(JSON.stringify(mixed), mixed.length);
const head: [string, ...number[]] = ["n", 1, 2];
console.log(head, head.length, typeof head[0], typeof head[1]);
