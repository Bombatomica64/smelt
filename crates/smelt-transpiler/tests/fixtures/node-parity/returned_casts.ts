// A value cast to a narrower type and returned as `unknown`, read before the
// `return` or not. The cast converts nothing: what comes back is the object.
class Point { n = 0; constructor(n: number) { this.n = n; } }

function fill(target: unknown, count: number): void { (target as { n: number }).n += count; }

function madeAndFilled(source: any): unknown {
    const made = new source.constructor(1) as { n: number };
    fill(made, 2);
    return made;
}

function made(source: any): unknown {
    return new source.constructor(4) as { n: number };
}

function madeByKind(source: any, kind: string): unknown {
    switch (kind) {
        case "a":
        case "b": {
            const result = new source.constructor(5) as { n: number };
            fill(result, 1);
            return result;
        }
        case "c":
            return new source.constructor(7) as { n: number };
        default:
            return undefined;
    }
}

const inClosure = (source: any, kind: string): unknown => {
    switch (kind) {
        case "a":
        case "b": {
            const result = new source.constructor(8) as { n: number };
            fill(result, 1);
            return result;
        }
        default:
            return new source.constructor(10) as { n: number };
    }
};

function count(value: unknown): string {
    return value === undefined ? "none" : String((value as { n: number }).n);
}

const point = new Point(0);
console.log(count(madeAndFilled(point)), count(made(point)));
console.log(["a", "b", "c", "d"].map((kind) => count(madeByKind(point, kind))).join(" "));
console.log(["a", "b", "c"].map((kind) => count(inClosure(point, kind))).join(" "));
