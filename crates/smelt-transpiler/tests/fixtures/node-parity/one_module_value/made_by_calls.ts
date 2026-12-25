let made = 0;
const make = (): any => { made++; return { xs: [made] }; };
const lazy: any = { v: make() };
const via = { v: () => lazy.v, w: () => lazy };
const alias = lazy;
const list: any[] = [lazy, alias, { v: make() }];
const fromList = [() => list[0], () => list[2].v];
function touch() { fromList[0]().v.xs.push('f'); fromList[1]().xs.push('g'); alias.extra = true; }
touch(); via.v().xs.push('h');
console.log(JSON.stringify(lazy), JSON.stringify(list), made, via.w() === list[1], fromList[1]() === list[2].v);
