// Every place a text append writes, and everyone who may still hold the old
// text: a copy taken before must never change.
class Writer {
  text = "";
  static log = "";
  private readonly tag: string;
  constructor(tag: string) {
    this.tag = tag;
  }
  reset(): string {
    this.text = "reset";
    return "x";
  }
  peek(): string {
    return "<" + this.text + ">";
  }
  add(piece: string): void {
    this.text += piece;
  }
  addNumber(n: number): void {
    this.text += n;
  }
  addReset(): void {
    this.text += this.reset();
  }
  addPeek(): void {
    this.text += this.peek();
  }
  double(): void {
    this.text += this.text;
  }
  addFrom(other: Writer): void {
    this.text += other.text;
  }
  chain(piece: string): void {
    this.text = this.text + piece + "!" + this.tag;
  }
  chainSelf(piece: string): void {
    this.text = this.text + piece + this.text;
  }
  value(piece: string): string {
    return (this.text += piece);
  }
  note(piece: string): void {
    Writer.log += piece;
  }
}

const writer = new Writer("t");
writer.add("a");
const early = writer.text;
writer.add("b");
console.log(early, writer.text);
writer.addNumber(1.5);
writer.double();
console.log(writer.text);
writer.addFrom(writer);
console.log(writer.text, early);
writer.addPeek();
console.log(writer.text);
writer.addReset();
console.log(writer.text);
const beforeChain = writer.text;
writer.chain("c");
writer.chainSelf("-");
console.log(beforeChain, writer.text, writer.value("v"), writer.text);
writer.note("n1");
const logged = Writer.log;
writer.note("n2");
console.log(logged, Writer.log);

// An accessor's setter runs once for each append.
class Counted {
  private stored = "";
  writes = 0;
  get text(): string {
    return this.stored;
  }
  set text(next: string) {
    this.writes += 1;
    this.stored = next;
  }
}
const counted = new Counted();
counted.text += "p";
counted.text = counted.text + "q" + "r";
console.log(counted.text, counted.writes);

// An interface value backed by a class or by a literal.
interface Sink {
  text: string;
}
function fill(sink: Sink, times: number): string {
  const start = sink.text;
  for (let i = 0; i < times; i++) sink.text += "s" + i;
  return start;
}
const literal: Sink = { text: "lit" };
console.log(fill(literal, 3), literal.text, fill(writer, 2), writer.text);

// A captured variable, written by a closure and read outside.
function collector(): { push: (piece: string) => string; read: () => string } {
  let all = "";
  return {
    push: (piece) => {
      const old = all;
      all += piece;
      all += all;
      return old;
    },
    read: () => all,
  };
}
const collect = collector();
console.log(collect.push("1"), collect.push("2"), collect.read());

function interleaved(): string {
  let s = "";
  const bump = (): string => {
    s += "b";
    return "r";
  };
  for (let i = 0; i < 3; i++) s += bump();
  s = bump() + s;
  return s;
}
console.log(interleaved());

// A module variable.
let out = "";
function emit(piece: string): string {
  out += piece;
  return piece;
}
emit("m");
const snapshot = out;
emit("n");
out += out;
out += emit("o");
out = out + "p" + out;
console.log(snapshot, out);

// A subclass sees the same field.
class Loud extends Writer {
  shout(piece: string): void {
    this.text += piece.toUpperCase();
  }
}
const loud = new Loud("l");
loud.add("quiet");
loud.shout("loud");
console.log(loud.text);

// An append that throws while computing its piece leaves the text alone.
function fail(): string {
  throw new Error("no piece");
}
try {
  loud.text += fail();
} catch {
  console.log("kept", loud.text);
}

// Optional and element places keep working.
const parts: string[] = ["x", "y"];
parts[0] += "z";
const table: Record<string, string> = { k: "v" };
table["k"] += "w";
console.log(parts.join(), table["k"]);
