class P {
  d: string;
  constructor(a: string, b: number = 2) {
    this.d = `${a} ${b}`;
  }
}
console.log((Reflect.construct(P, ["rc"]) as P).d, (Reflect.construct(P, ["rc", 5]) as P).d);
export {};
