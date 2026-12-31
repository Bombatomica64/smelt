// `undefined !== x` and `null === x` say of `x` what the tests with `x` on the left do.
type Shape = { kind: 'a'; f: number | undefined } | { kind: 'b'; f: number | undefined } | { kind: 'c'; f: number | undefined };
const show = (shape: Shape): string => `${shape.kind}:${shape.f}`;

function found(shapes: Map<string, Shape>, key: string): string {
  const shape = shapes.get(key);
  if (undefined !== shape) {
    let text = '';
    switch (shape.kind) {
      case 'a':
      case 'c': {
        const { f } = shape;
        text += f;
        break;
      }
      default: text += 'other';
    }
    const f: number | undefined = shape.f;
    return text + f + show(shape);
  }
  return 'none';
}

function left(shape: Shape | undefined): string {
  if (undefined === shape) return 'none';
  return shape.kind + (shape.f ?? 'absent');
}

function nothing(shape: Shape | null): string {
  if (null === shape) return 'null';
  return shape.kind + (shape.f ?? 'absent');
}

function loose(shape: Shape | null | undefined): string {
  return null != shape ? show(shape) + shape.f : `${shape}`;
}

function arms(value: string | number | null): string {
  if (null !== value) return typeof value === 'string' ? value.trim() : value.toFixed(1);
  return 'null';
}

const shapes = new Map<string, Shape>([['x', { kind: 'a', f: 1 }], ['y', { kind: 'b', f: undefined }]]);
console.log(found(shapes, 'x'), found(shapes, 'y'), found(shapes, 'z'));
for (const shape of [...shapes.values()]) console.log(left(shape), nothing(shape), loose(shape));
console.log(left(undefined), nothing(null), loose(null), loose(undefined));
console.log(arms(' a '), arms(2), arms(null));
