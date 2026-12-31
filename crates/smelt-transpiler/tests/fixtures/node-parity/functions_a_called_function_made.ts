// A missing element given to a function that a called function made, or that is kept in a list or a record.
import { farther } from "./sinks.ts";

function teller<T>(out: string[]): (item: T) => void {
  return (item: T): void => { out.push(item === undefined ? "absent" : "there"); };
}
function tells<T>(items: T[]): string {
  const out: string[] = [];
  const tell = teller<T>(out);
  tell(items[items.length] as T);
  tell(items[0]!);
  return out.join();
}
function tellerOn<T>(out: string[]): (item: T) => void { return teller<T>(out); }
function tellsOn<T>(items: T[]): string {
  const out: string[] = [];
  const all = [tellerOn<T>(out)];
  all[0]!(items[items.length] as T);
  all[0]!(items[0]!);
  return out.join();
}
interface Asked<V> { ask?: (item: V) => string }
function asker<T>(asked: Asked<T>): void { asked.ask = (item: T): string => (item === undefined ? "absent" : "there"); }
function asks<T>(items: T[]): string {
  const asked: Asked<T> = {};
  asker(asked);
  return asked.ask!(items[items.length] as T) + asked.ask!(items[0]!);
}
interface Sink<V> { put: (item: V) => void }
function sink<T>(into: T[]): Sink<T> { return { put: (item: T): void => { into.push(item); } }; }
function sinks<T>(items: T[]): string {
  const list: T[] = [];
  const to = sink<T>(list);
  to.put(items[items.length] as T);
  let said = "";
  for (const item of list) said += item === undefined ? "absent " : "there ";
  return said;
}
function through<T>(into: T[]): Sink<T> { return sink<T>(into); }
function twice<T>(items: T[]): string {
  const list: T[] = [];
  const all = [through<T>(list)].slice();
  all[0]!.put(items[items.length] as T);
  let said = "";
  for (const item of list) said += item === undefined ? "absent " : "there ";
  return said;
}
// It is left in a record the called function was given, and shares the list that one answers.
interface Kept<V> { put?: (item: V) => void }
function handed<T>(items: T[], kept: Kept<T>): T[] {
  const made = items.slice();
  kept.put = (item: T): void => { made.push(item); };
  return made;
}
function readsHanded<T>(items: T[], from: T[]): string {
  const kept: Kept<T> = {};
  const made = handed(items, kept);
  kept.put!(from[from.length] as T);
  let said = "";
  for (const item of made) said += item === undefined ? "absent " : "there ";
  return said;
}
// The same through two calls, and in another module.
function handedOn<T>(items: T[], kept: Kept<T>): T[] { return handed(items, kept); }
function readsHandedOn<T>(items: T[], from: T[]): string {
  const kept: Kept<T> = {};
  const made = handedOn(items, kept);
  kept.put!(from[from.length] as T);
  let said = "";
  for (const item of made) said += item === undefined ? "absent " : "there ";
  return said;
}
function readsFar<T>(items: T[], from: T[]): string {
  const list = items.slice();
  const to = farther<T>(list);
  to.put(from[from.length] as T);
  let said = "";
  for (const item of list) said += item === undefined ? "absent " : "there ";
  return said;
}
console.log(readsHanded(["a"], ["b"]), readsHandedOn(["a"], ["b"]), readsFar(["a"], ["b"]));
console.log(tells(["a"]), tellsOn(["a"]), asks(["a"]), sinks(["a"]), twice(["a"]));

// An element given as it is read.
function puts<T>(item: T, into: T[]): void { into.push(item); }
function sameKind<T>(items: T[], into: T[]): string {
  puts(items[items.length]!, into);
  let said = "";
  for (const item of into) said += item === undefined ? "absent " : "there ";
  return said;
}
// a function made here, called where it is kept
function byField<T>(items: T[], into: T[]): string {
  const box = { put: (item: T): void => { into.push(item); } };
  box.put(items[items.length] as T);
  let said = "";
  for (const item of into) said += item === undefined ? "absent " : "there ";
  return said;
}
function byItem<T>(items: T[], into: T[]): string {
  const all = [(item: T): void => { into.push(item); }];
  all[0]!(items[items.length] as T);
  let said = "";
  for (const item of into) said += item === undefined ? "absent " : "there ";
  return said;
}
console.log(sameKind(["a"], ["b"]), byField(["a"], ["b"]), byItem(["a"], ["b"]));
