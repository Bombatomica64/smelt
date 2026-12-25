// A wrapped function kept in an object, called as its method: it receives the object.
function wrap<T extends (...args: any[]) => any>(value: T): T {
  return value;
}
const who = wrap(function (this: unknown, n: number): string {
  return `${this === undefined ? "none" : Object.keys(this as object).join("+")} ${n}`;
});
const holder = { who };
const bare = wrap((n: number): string => `bare ${n}`);
const second = { bare };
function viaHolder(n: number): string { return `${(holder as any).who(n)} ${second.bare(n)}`; }
function direct(n: number): string { return holder.who(n); }
console.log(viaHolder(1), direct(2), who.call(undefined, 3));
export {};
