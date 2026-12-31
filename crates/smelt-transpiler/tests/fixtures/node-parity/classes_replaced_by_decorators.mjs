var __esDecorate = (this && this.__esDecorate) || function (ctor, descriptorIn, decorators, contextIn, initializers, extraInitializers) {
    function accept(f) { if (f !== void 0 && typeof f !== "function") throw new TypeError("Function expected"); return f; }
    var kind = contextIn.kind, key = kind === "getter" ? "get" : kind === "setter" ? "set" : "value";
    var target = !descriptorIn && ctor ? contextIn["static"] ? ctor : ctor.prototype : null;
    var descriptor = descriptorIn || (target ? Object.getOwnPropertyDescriptor(target, contextIn.name) : {});
    var _, done = false;
    for (var i = decorators.length - 1; i >= 0; i--) {
        var context = {};
        for (var p in contextIn) context[p] = p === "access" ? {} : contextIn[p];
        for (var p in contextIn.access) context.access[p] = contextIn.access[p];
        context.addInitializer = function (f) { if (done) throw new TypeError("Cannot add initializers after decoration has completed"); extraInitializers.push(accept(f || null)); };
        var result = (0, decorators[i])(kind === "accessor" ? { get: descriptor.get, set: descriptor.set } : descriptor[key], context);
        if (kind === "accessor") {
            if (result === void 0) continue;
            if (result === null || typeof result !== "object") throw new TypeError("Object expected");
            if (_ = accept(result.get)) descriptor.get = _;
            if (_ = accept(result.set)) descriptor.set = _;
            if (_ = accept(result.init)) initializers.unshift(_);
        }
        else if (_ = accept(result)) {
            if (kind === "field") initializers.unshift(_);
            else descriptor[key] = _;
        }
    }
    if (target) Object.defineProperty(target, contextIn.name, descriptor);
    done = true;
};
var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
let made = 0;
function counted(Base, _context) {
    return class extends Base {
        static label = "counted";
        stamp = ++made;
        describe() { return "stamp " + this.stamp; }
    };
}
let Shape = (() => {
    let _classDecorators = [counted];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Shape = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Shape = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        side;
        static origin = "zero";
        constructor(side) {
            this.side = side;
        }
        area() { return this.side * this.side; }
        static unit() { return new Shape(1); }
        static {
            __runInitializers(_classThis, _classExtraInitializers);
        }
    };
    return Shape = _classThis;
})();
export { Shape };
let Circle = (() => {
    let _classDecorators = [counted];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    let _classSuper = Shape;
    var Circle = class extends _classSuper {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(_classSuper[Symbol.metadata] ?? null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Circle = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        area() { return Math.round(3 * this.side); }
    };
    return Circle = _classThis;
})();
function show(shape) { return shape.area() + " " + (shape instanceof Shape); }
console.log(show(new Shape(3)), show(new Circle(4)), show(Shape.unit()));
console.log(made, Shape.origin, Shape.name, Circle.origin);
console.log(new Shape(2).describe(), Shape.label);
console.log(new Circle(1) instanceof Shape, new Shape(1) instanceof Circle);
// The class that stands there is as generic as the one written.
let Pair = (() => {
    let _classDecorators = [counted];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Pair = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Pair = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        first;
        second;
        constructor(first, second) {
            this.first = first;
            this.second = second;
        }
        swap() { return new Pair(this.second, this.first); }
    };
    return Pair = _classThis;
})();
export { Pair };
function first(pair) { return pair.first; }
const number = first(new Pair(1, "a"));
console.log(number + 1, new Pair(1, "a").swap().first, new Pair(1, 2) instanceof Pair);
