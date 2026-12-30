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
// What a decorator adds with addInitializer runs with the class or with each instance.
const registry = [];
function bound(value, context) {
    context.addInitializer(function () { registry.push(`init ${String(context.name)}`); });
}
let A = (() => {
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_two_decorators;
    let _one_decorators;
    return class A {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _one_decorators = [bound];
            _static_two_decorators = [bound];
            __esDecorate(this, null, _static_two_decorators, { kind: "method", name: "two", static: true, private: false, access: { has: obj => "two" in obj, get: obj => obj.two }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _one_decorators, { kind: "method", name: "one", static: false, private: false, access: { has: obj => "one" in obj, get: obj => obj.one }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        x = (__runInitializers(this, _instanceExtraInitializers), registry.push("field"));
        one() { return 1; }
        static two() { return 2; }
        static s = (__runInitializers(this, _staticExtraInitializers), registry.push("static"));
    };
})();
let B = (() => {
    let _classSuper = A;
    let _instanceExtraInitializers = [];
    let _three_decorators;
    return class B extends _classSuper {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(_classSuper[Symbol.metadata] ?? null) : void 0;
            _three_decorators = [bound];
            __esDecorate(this, null, _three_decorators, { kind: "method", name: "three", static: false, private: false, access: { has: obj => "three" in obj, get: obj => obj.three }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        three() { return this.one() + 2; }
        one() { return 10; }
        constructor() {
            super(...arguments);
            __runInitializers(this, _instanceExtraInitializers);
        }
    };
})();
console.log(new A().one(), new B().three(), A.two(), registry.join());
export {};
