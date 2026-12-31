// A decorated method taken as a value is the one its class has, on the instance the call names.
const log: string[] = [];
type Method = (this: any, ...args: any[]) => any;
function traced(tag: string) {
  return function (value: Method, context: ClassMethodDecoratorContext): Method {
    return function (this: any, ...args: any[]) { log.push(`${tag} ${String(context.name)}(${args.join(",")})`); return value.call(this, ...args); };
  };
}
class Counter { count = 0; @traced("outer") @traced("inner") add(by: number): number { this.count += by; return this.count; } }
class Loud extends Counter { @traced("loud") override add(by: number): number { return super.add(by * 2) + 100; } }
const c = new Counter();
const l = new Loud();
const loose = c.add;
console.log(l.add(1), loose.call(l, 5), loose.apply(l, [1]), c.add.bind(l)(2), l.count, c.count);
console.log(log.join("; "));
export {};
