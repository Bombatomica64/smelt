const falsey: unknown[] = [null, undefined, false, 0, NaN, ''];
function f1() { return falsey; }
console.log(f1() === falsey, falsey.map((v) => typeof v).join());
const conf: any = { on: true, names: ['a', 'b'], size: { w: 1, h: 2 } };
const pick = { size: () => conf.size, names: () => conf.names };
function widen() { pick.size().w += 1; conf.size.h *= 5; return conf.size; }
widen();
console.log(JSON.stringify(conf), pick.size() === conf.size, widen() === pick.size());
const { size } = conf;
size.w = 100;
console.log(pick.size().w, conf.size.w);
const order: string[] = [];
const handlers: any = { a: [(s: string) => order.push('a' + s)], b: [(s: string) => order.push('b' + s)] };
function fire(k: string, s: string) { for (const h of handlers[k]) h(s); }
handlers.a.push((s: string) => order.push('a2' + s));
fire('a', '1'); fire('b', '2');
console.log(order.join(), handlers.a.length);
var late: any = { xs: [1] };
let soon: any = { xs: [1] };
const both = [() => late.xs, () => soon.xs];
both[0]().push(2); both[1]().push(2); late.xs.push(3); soon.xs.push(3);
console.log(late.xs.length, soon.xs.length);
