type Constructor<T = object> = new (...args: any[]) => T;
class Point { constructor(public x = 1) {} at() { return "p" + this.x; } }
class Name { at() { return "n"; } }
function Both<T extends Constructor<Point>, U extends Constructor>(Name: T, Other: U, Point: string) {
  const a = class extends Name { tag = Point; };
  const b = class extends Other { tag = Point + "2"; };
  return new a(3).at() + new a().tag + new b().tag + (new b() instanceof Other);
}
console.log(Both(Point, Name, "t"));
function Same<T extends Constructor<{ at(): string }>>(Base: T) { class Point extends Base { at() { return "own " + super.at() + Point.name; } } return Point; }
const S = Same(Point), S2 = Same(Name);
console.log(new S(2).at(), S.name, new S2().at(), new S() instanceof Point, new S2() instanceof Point);
