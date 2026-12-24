// A tuple of a class instance, of a computed constant, of a static object and of
// an imported constant is written in place, and every reader sees the write.
import { imported } from "./shapes.ts";
import * as shapes from "./shapes.ts";

class Holder {
  pair: [number, number] = [1, 2];
  static inner: { pair: [number, number] } = { pair: [3, 4] };
}

interface Shape {
  pair: [number, number];
}

function make(): Shape {
  return { pair: [1, 2] };
}

const instance = new Holder();
const computed = make();

function write_instance(): number {
  instance.pair[0] = 5;
  instance.pair[0]++;
  instance.pair[1] += 3;
  return instance.pair[0];
}

function destructure_instance(): string {
  [instance.pair[0], instance.pair[1]] = [8, 9];
  return instance.pair.join();
}

function write_computed(): number {
  computed.pair[0] = 5;
  computed.pair[0]++;
  computed.pair[1] += 3;
  return computed.pair[0];
}

function write_static(): string {
  Holder.inner.pair[0]++;
  Holder.inner.pair[1] = 6;
  return Holder.inner.pair.join();
}

function write_imported(): number {
  imported.pair[0] = 5;
  imported.pair[1]++;
  return imported.pair[0];
}

function write_namespace(): number {
  shapes.imported.pair[0] += 2;
  return shapes.imported.pair[0];
}

console.log(write_instance(), instance.pair.join());
console.log(destructure_instance(), instance.pair.join());
console.log(write_computed(), computed.pair.join());
console.log(write_static(), Holder.inner.pair.join());
console.log(write_imported(), imported.pair.join());
console.log(write_namespace(), imported.pair.join());
