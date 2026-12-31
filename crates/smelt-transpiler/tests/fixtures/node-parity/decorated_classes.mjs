var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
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
const log = [];
function register(value, context) {
    log.push("register " + context.kind + " " + context.name + " " + value.name);
}
function tagged(tag) {
    log.push("make " + tag);
    return (value, context) => {
        log.push("call " + tag);
        context.addInitializer(function () { log.push("added " + tag + " " + this.origin); });
    };
}
function noted(value, context) {
    log.push("member " + String(context.name));
    return function () { return value.call(this) + 0.5; };
}
function step(name) { log.push("static " + name); return name; }
// The decorators are evaluated from the first to the last and called from the last to the first, after those of the
// members and before the static fields. What they add runs after these.
let Point = (() => {
    let _classDecorators = [register, tagged("a"), tagged("b")];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    let _instanceExtraInitializers = [];
    let _twice_decorators;
    var Point = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _twice_decorators = [noted];
            __esDecorate(this, null, _twice_decorators, { kind: "method", name: "twice", static: false, private: false, access: { has: obj => "twice" in obj, get: obj => obj.twice }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Point = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        x = __runInitializers(this, _instanceExtraInitializers);
        static origin = step("origin");
        constructor(x) {
            this.x = x;
        }
        twice() { return this.x * 2; }
        static { step("block"); }
        static at(x) { return new Point(x); }
        static {
            __runInitializers(_classThis, _classExtraInitializers);
        }
    };
    return Point = _classThis;
})();
export { Point };
console.log(log.splice(0).join("\n"));
console.log(new Point(3).twice(), Point.at(4).x, Point.origin);
// Nothing but the decorator, which is given the class.
const known = new Map();
function sealed(value, { name }) { known.set(name ?? "", value); }
let Bare = (() => {
    let _classDecorators = [sealed];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Bare = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Bare = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
    };
    return Bare = _classThis;
})();
console.log(known.get("Bare").name, new Bare() instanceof Bare, known.size);
// With a type parameter, a base and a decorated base.
let Box = (() => {
    let _classDecorators = [sealed];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Box = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Box = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        held = [];
        put(one) { return this.held.push(one); }
    };
    return Box = _classThis;
})();
let Pixel = (() => {
    let _classDecorators = [sealed];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    let _classSuper = Point;
    var Pixel = class extends _classSuper {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(_classSuper[Symbol.metadata] ?? null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Pixel = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _classExtraInitializers);
        }
        depth;
        constructor(x, depth) {
            super(x);
            this.depth = depth;
        }
    };
    return Pixel = _classThis;
})();
const box = new Box();
console.log(box.put("a"), box.held[0].length, new Pixel(5, 2).twice(), [...known.keys()].join());
// A decorator with a type of its own for the class it takes.
function counted(value, context) {
    context.addInitializer(() => { value.count += 10; });
}
let Tally = (() => {
    let _classDecorators = [counted];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Tally = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Tally = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        static count = 1;
        static next() { return ++this.count; }
        static {
            __runInitializers(_classThis, _classExtraInitializers);
        }
    };
    return Tally = _classThis;
})();
console.log(Tally.next());
// Made on each call, and an expression with a name.
function make(tag) {
    let Made = (() => {
        let _classDecorators = [tagged(tag)];
        let _classDescriptor;
        let _classExtraInitializers = [];
        let _classThis;
        var Made = class {
            static { _classThis = this; }
            static {
                const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
                __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
                Made = _classThis = _classDescriptor.value;
                if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            }
            static origin = "in " + tag;
            read() { return tag; }
            static {
                __runInitializers(_classThis, _classExtraInitializers);
            }
        };
        return Made = _classThis;
    })();
    return new Made().read();
}
console.log(make("c"), make("d"), log.splice(0).join());
const Named = (() => {
    let _classDecorators = [tagged("e")];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    var Inner = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Inner = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        static origin = "inner";
        static {
            __runInitializers(_classThis, _classExtraInitializers);
        }
    };
    return Inner = _classThis;
})();
console.log(Named.name, Named.origin, log.splice(0).join());
