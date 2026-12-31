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
// Decorated fields of classes in functions, of subclasses, of odd names, with stores.
function plus(by) { return (_value, _context) => (value) => value + by; }
const asked = [];
function tracked(value, context) {
    asked.push(context.access.has);
    return { set(v) { value.set.call(this, v + 1); } };
}
function make(start) {
    let Local = (() => {
        let _at_decorators;
        let _at_initializers = [];
        let _at_extraInitializers = [];
        let _step_decorators;
        let _step_initializers = [];
        let _step_extraInitializers = [];
        return class Local {
            static {
                const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
                _at_decorators = [plus(start)];
                _step_decorators = [tracked];
                __esDecorate(this, null, _step_decorators, { kind: "accessor", name: "step", static: false, private: false, access: { has: obj => "step" in obj, get: obj => obj.step, set: (obj, value) => { obj.step = value; } }, metadata: _metadata }, _step_initializers, _step_extraInitializers);
                __esDecorate(null, null, _at_decorators, { kind: "field", name: "at", static: false, private: false, access: { has: obj => "at" in obj, get: obj => obj.at, set: (obj, value) => { obj.at = value; } }, metadata: _metadata }, _at_initializers, _at_extraInitializers);
                if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            }
            at = __runInitializers(this, _at_initializers, 1);
            #step_accessor_storage = (__runInitializers(this, _at_extraInitializers), __runInitializers(this, _step_initializers, start));
            get step() { return this.#step_accessor_storage; }
            set step(value) { this.#step_accessor_storage = value; }
            twice() { return this.at * 2 + this.step; }
            constructor() {
                __runInitializers(this, _step_extraInitializers);
            }
        };
    })();
    return new Local();
}
const one = make(10);
const two = make(20);
one.step = 5;
console.log(one.twice(), two.twice(), one.at, two.at);
let Base = (() => {
    let _size_decorators;
    let _size_initializers = [];
    let _size_extraInitializers = [];
    let _member_decorators;
    let _member_initializers = [];
    let _member_extraInitializers = [];
    let _member_decorators_1;
    let _member_initializers_1 = [];
    let _member_extraInitializers_1 = [];
    return class Base {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _size_decorators = [plus(1)];
            _member_decorators = [plus(1)];
            _member_decorators_1 = [plus(1)];
            __esDecorate(null, null, _size_decorators, { kind: "field", name: "size", static: false, private: false, access: { has: obj => "size" in obj, get: obj => obj.size, set: (obj, value) => { obj.size = value; } }, metadata: _metadata }, _size_initializers, _size_extraInitializers);
            __esDecorate(null, null, _member_decorators, { kind: "field", name: "odd name", static: false, private: false, access: { has: obj => "odd name" in obj, get: obj => obj["odd name"], set: (obj, value) => { obj["odd name"] = value; } }, metadata: _metadata }, _member_initializers, _member_extraInitializers);
            __esDecorate(null, null, _member_decorators_1, { kind: "field", name: "computed", static: false, private: false, access: { has: obj => "computed" in obj, get: obj => obj["computed"], set: (obj, value) => { obj["computed"] = value; } }, metadata: _metadata }, _member_initializers_1, _member_extraInitializers_1);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        size = __runInitializers(this, _size_initializers, 1);
        "odd name" = (__runInitializers(this, _size_extraInitializers), __runInitializers(this, _member_initializers, 2));
        ["computed"] = (__runInitializers(this, _member_extraInitializers), __runInitializers(this, _member_initializers_1, 3));
        #kept_accessor_storage = (__runInitializers(this, _member_extraInitializers_1), 5);
        get kept() { return this.#kept_accessor_storage; }
        set kept(value) { this.#kept_accessor_storage = value; }
        #low_accessor_storage = 1;
        get low() { return this.#low_accessor_storage; }
        set low(value) { this.#low_accessor_storage = value; }
        lows() { return ++this.low; }
    };
})();
let Derived = (() => {
    let _classSuper = Base;
    let _size_decorators;
    let _size_initializers = [];
    let _size_extraInitializers = [];
    let _kept_decorators;
    let _kept_initializers = [];
    let _kept_extraInitializers = [];
    return class Derived extends _classSuper {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(_classSuper[Symbol.metadata] ?? null) : void 0;
            _size_decorators = [plus(100)];
            _kept_decorators = [tracked];
            __esDecorate(this, null, _kept_decorators, { kind: "accessor", name: "kept", static: false, private: false, access: { has: obj => "kept" in obj, get: obj => obj.kept, set: (obj, value) => { obj.kept = value; } }, metadata: _metadata }, _kept_initializers, _kept_extraInitializers);
            __esDecorate(null, null, _size_decorators, { kind: "field", name: "size", static: false, private: false, access: { has: obj => "size" in obj, get: obj => obj.size, set: (obj, value) => { obj.size = value; } }, metadata: _metadata }, _size_initializers, _size_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        size = __runInitializers(this, _size_initializers, 5);
        #kept_accessor_storage = (__runInitializers(this, _size_extraInitializers), __runInitializers(this, _kept_initializers, 50));
        get kept() { return this.#kept_accessor_storage; }
        set kept(value) { this.#kept_accessor_storage = value; }
        more() { return super.kept + this.kept; }
        constructor() {
            super(...arguments);
            __runInitializers(this, _kept_extraInitializers);
        }
    };
})();
const base = new Base();
const derived = new Derived();
derived.kept = 1;
base.kept++;
console.log(base.size, derived.size, base["odd name"], base["computed"], base.kept, derived.kept, derived.more(), derived.lows());
console.log(asked.map((has) => `${has(one)}${has(derived)}${has({})}`).join());
export {};
