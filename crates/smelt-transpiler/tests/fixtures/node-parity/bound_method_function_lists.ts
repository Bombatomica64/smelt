// A bound generic method and the caller hold one list of functions, though the
// method's own functions have another type.
type Listener<T> = (value: T) => void;
class Bus {
  on<T>(listeners: Listener<T>[], next: Listener<T>): number { listeners.push(next); return listeners.length; }
  off<T>(listeners: Listener<T>[], which: Listener<T>): boolean { const at = listeners.indexOf(which); if (at < 0) return false; listeners.splice(at, 1); return true; }
  turn<T>(listeners: Listener<T>[]): void { listeners.reverse(); }
  emit<T>(listeners: Listener<T>[], value: T): void { for (const each of listeners) each(value); }
}
const bus = new Bus();
const heard: number[] = [];
const listeners: Listener<number>[] = [(n) => heard.push(n)];
const on = bus.on.bind(bus);
console.log(on(listeners, (n: number) => heard.push(n * 10)), listeners.length);
bus.emit(listeners, 4);
console.log(heard.join());
const off = bus.off.bind(bus);
const turn = bus.turn.bind(bus);
const loud = (n: number): void => { heard.push(n * 100); };
listeners.push(loud);
turn(listeners);
console.log(listeners[0] === loud, listeners.length);
for (let round = 0; round < 60001; round += 1) { turn(listeners); listeners.reverse(); turn(listeners); }
console.log(listeners[2] === loud, off(listeners, loud), off(listeners, loud), listeners.length);
heard.length = 0;
bus.emit(listeners, 5);
console.log(heard.join());
