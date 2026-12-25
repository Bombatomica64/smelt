// Every call names the method on the erased value itself, outside of any closure.
class Sink {
  pushAll(xs: number[]): number { xs.push(9); return xs.length; }
  static pushAll(xs: string[]): number { xs.push("s"); return xs.length; }
}
const s: any = new Sink(); const S: any = Sink;
const mine: any = JSON.parse("[1,2]");
console.log(s.pushAll([1]), S.pushAll(["a"]), s.pushAll(mine), JSON.stringify(mine));
