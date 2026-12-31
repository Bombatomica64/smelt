// The context of a field: `addInitializer`, `access`, computed keys, generics.
type Reader = { name: string; get: (of: any) => unknown; set: (of: any, v: any) => void; has: (of: any) => boolean };
const readers: Reader[] = [];
const log: string[] = [];
function exposed(_value: undefined, context: ClassFieldDecoratorContext): void {
  readers.push({ name: String(context.name), get: context.access.get, set: context.access.set, has: context.access.has });
}
function after(tag: string) {
  return function (_value: unknown, context: ClassFieldDecoratorContext | ClassMethodDecoratorContext | ClassAccessorDecoratorContext): void {
    context.addInitializer(function (this: any) { log.push(`${tag} ${String(context.name)} ${this.first}`); });
  };
}
const key = "made" + "Up";
class Pair<T> {
  @exposed @after("x") @after("y") first: T | undefined = undefined;
  @after("z") second = 2;
  @exposed [key] = 9;
  @after("m") run(): number { return 1; }
  @after("a") accessor third = 3;
}
const pair = new Pair<string>();
const [first, made] = readers;
if (first && made) {
  console.log(first.name, first.get(pair), first.has(pair), first.has({})); first.set(pair, "set"); console.log(pair.first);
  console.log(made.name, made.get(pair)); 
}
console.log(pair.run(), pair.third, pair.second);
console.log(log.join("; "));
export {};
