// A listener the constructor registers on an emitter held in the instance's
// own field: instance -> emitter -> listener -> instance.
//
// The listener captures the instance weakly so the pair is freed with the
// instance (docs/design/memory.md, rule W3). An emitter that outlives the
// instance's other handles must still run the listener, with the instance
// alive. Emitting through the field while the listener writes the instance
// (`this.hits += 1`) must not hold a borrow of the instance across the call.

import { EventEmitter } from "node:events";

let total = 0;

class Conn {
  em = new EventEmitter();
  hits = 0;
  label: string;
  constructor(label: string) {
    this.label = label;
    this.em.on("data", (n: number) => {
      this.hits += n;
      total += n;
    });
  }
  pump(n: number): number {
    this.em.emit("data", n);
    return this.hits;
  }
}

function detached(label: string): EventEmitter {
  const c = new Conn(label);
  c.pump(1);
  return c.em;
}

const c = new Conn("a");
console.log(c.pump(2), c.pump(3));
c.em.emit("data", 4);
console.log(c.hits);

const e = detached("b");
e.emit("data", 10);
e.emit("data", 20);
console.log(total);

for (let i = 0; i < 1000; i++) {
  const t = new Conn("loop");
  t.pump(1);
}
console.log(total);
