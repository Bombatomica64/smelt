// `receiver?.method(..)` for every kind of receiver, inside `try`.
interface Sink { take(parts: string[]): number; }
class A implements Sink { take(parts: string[]): number { if (parts.length > 1) throw new Error('A'); return parts.length; } }
class B { take(parts: string[]): number { if (parts.length > 2) throw new Error('B'); return parts.length * 10; } }
class Box<T> {
  constructor(readonly value: T, readonly bad: boolean) {}
  get(keys: string[]): T { if (this.bad) throw new Error('box ' + keys.length); return this.value; }
}
const split = (path: string): string[] => path.split('/').filter((part) => part !== '');

function viaInterface(sink: Sink | undefined, path: string): string {
  try { return String(sink?.take(path.split('/').filter((p) => p !== ''))); } catch (e) { return 'caught ' + (e as Error).message; }
}
function viaUnion(sink: A | B | undefined, path: string): string {
  try { return String(sink?.take(path.split('/').filter((p) => p !== ''))); } catch (e) { return 'caught ' + (e as Error).message; }
}
function viaParam<S extends Sink>(sink: S | undefined, path: string): string {
  try { return String(sink?.take(path.split('/').filter((p) => p !== ''))); } catch (e) { return 'caught ' + (e as Error).message; }
}
function viaBox<T>(box: Box<T> | undefined, path: string): string {
  try { return String(box?.get(path.split('/').filter((p) => p !== ''))); } catch (e) { return 'caught ' + (e as Error).message; }
}
function plainInterface(sink: Sink | undefined, parts: string[]): string {
  try { return String(sink?.take(parts)); } catch (e) { return 'caught ' + (e as Error).message; }
}
function plainUnion(sink: A | B | undefined, parts: string[]): string {
  try { return String(sink?.take(parts)); } catch (e) { return 'caught ' + (e as Error).message; }
}
function plainParam<S extends Sink>(sink: S | undefined, parts: string[]): string {
  try { return String(sink?.take(parts)); } catch (e) { return 'caught ' + (e as Error).message; }
}
function plainBox<T>(box: Box<T> | undefined, parts: string[]): string {
  try { return String(box?.get(parts)); } catch (e) { return 'caught ' + (e as Error).message; }
}
for (const path of ['/a', '/a/b', '/a/b/c']) {
  const parts = split(path);
  console.log(path, viaInterface(new A(), path), viaInterface(undefined, path), viaUnion(new A(), path), viaUnion(new B(), path), viaUnion(undefined, path), viaParam(new A(), path), viaParam<A>(undefined, path));
  console.log(viaBox(new Box('v', false), path), viaBox(new Box(3, true), path), viaBox<string>(undefined, path));
  console.log(plainInterface(new A(), parts), plainInterface(undefined, parts), plainUnion(new A(), parts), plainUnion(new B(), parts), plainUnion(undefined, parts), plainParam(new A(), parts), plainParam<A>(undefined, parts));
  console.log(plainBox(new Box('v', false), parts), plainBox(new Box(3, true), parts), plainBox<string>(undefined, parts));
}
