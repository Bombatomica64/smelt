/** `Object.assign`, `create`, `getPrototypeOf` and `setPrototypeOf` as values do what a call does. */
const { assign, create, getPrototypeOf, setPrototypeOf } = Object;
const target: any = { a: 1 };
console.log(assign(target, { b: 2 }, null, { a: 3 }), target, assign(target) === target);
const proto = { p: 1 }, made: any = create(proto);
console.log(made.p, Object.keys(made), getPrototypeOf(made) === proto, getPrototypeOf(create(null)));
const linked: any = {}; console.log(setPrototypeOf(linked, proto) === linked, getPrototypeOf(linked) === proto);
const merge = Object.assign; console.log([{ x: 1 }, { y: 2 }].reduce((all: any, one) => merge(all, one), {}), merge.name, merge.length, create.length);
export {};
