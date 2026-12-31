// A class at a constructor type is the class, whichever type reads it.
type AnyClass = abstract new (...args: any) => object;
type Sized = { size: number };
type Shaped = new (size: number) => Sized;
const known = new Map<string, AnyClass>();
const list: AnyClass[] = [];
const shapes: Shaped[] = [];
function sealed(name: string, value: AnyClass): void { known.set(name, value); list.push(value); }
function shape(value: Shaped): Shaped { shapes.push(value); return value; }
function early(): void { sealed("Later", Later); }
class Bare {}
class Other {}
class Later {}
class Square { static made = 0; constructor(readonly size: number) { Square.made += 1; } static same(value: Shaped): boolean { return value === this; } }
class Round { constructor(readonly size: number) {} }
abstract class Base { abstract area(): number }
class Tile extends Base { area(): number { return 4; } }
class Box<T> { constructor(readonly held: T) {} }
type Boxes = new (held: string) => Box<string>;
function boxes(value: Boxes): Boxes { return value; }
early();
sealed("Bare", Bare); sealed("Other", Other);
const got = known.get("Bare");
console.log(list[1] === Bare, list[1] === list[1], known.get("Bare") === Bare, got === Bare, known.get("Bare") === Other, got === got, list.includes(Bare), list.indexOf(Other));
console.log(known.get("Later") === Later);
shape(Square); shape(Round);
console.log(shapes[0] === Square, shapes[1] === Square, shape(Square) === shapes[0], Square.same(Square), Square.same(Round));
const plain: unknown = shapes[0];
console.log(plain === Square, typeof plain, new (plain as Shaped)(5).size, Square.made, (plain as { made: number }).made);
sealed("Base", Base); sealed("Tile", Tile);
console.log(known.get("Base") === Base, known.get("Tile") === Tile, known.get("Tile") === Base);
console.log(boxes(Box) === Box, new (boxes(Box))("text").held);
const direct: AnyClass = Bare;
console.log(direct === list[1], direct === Bare);
export {};
