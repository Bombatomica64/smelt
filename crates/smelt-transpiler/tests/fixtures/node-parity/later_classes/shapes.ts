export class Shape {
  sides = 1;
  lengths = [1, 2];
  names = new Map<string, number>([["a", 1]]);
  other?: Shape;
  constructor(readonly tag: string) {}
  get half() {
    return this.sides / 2;
  }
}

export class Named extends Shape {
  title = "x";
}
