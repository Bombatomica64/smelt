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
var __propKey = (this && this.__propKey) || function (x) {
    return typeof x === "symbol" ? x : "".concat(x);
};
const readers = [];
const log = [];
function exposed(_value, context) {
    readers.push({ name: String(context.name), get: context.access.get, set: context.access.set, has: context.access.has });
}
function after(tag) {
    return function (_value, context) {
        context.addInitializer(function () { log.push(`${tag} ${String(context.name)} ${this.first}`); });
    };
}
const key = "made" + "Up";
let Pair = (() => {
    var _a;
    let _instanceExtraInitializers = [];
    let _first_decorators;
    let _first_initializers = [];
    let _first_extraInitializers = [];
    let _second_decorators;
    let _second_initializers = [];
    let _second_extraInitializers = [];
    let _member_decorators;
    let _member_initializers = [];
    let _member_extraInitializers = [];
    let _run_decorators;
    let _third_decorators;
    let _third_initializers = [];
    let _third_extraInitializers = [];
    return class Pair {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _run_decorators = [after("m")];
            _third_decorators = [after("a")];
            __esDecorate(this, null, _run_decorators, { kind: "method", name: "run", static: false, private: false, access: { has: obj => "run" in obj, get: obj => obj.run }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _third_decorators, { kind: "accessor", name: "third", static: false, private: false, access: { has: obj => "third" in obj, get: obj => obj.third, set: (obj, value) => { obj.third = value; } }, metadata: _metadata }, _third_initializers, _third_extraInitializers);
            __esDecorate(null, null, _first_decorators, { kind: "field", name: "first", static: false, private: false, access: { has: obj => "first" in obj, get: obj => obj.first, set: (obj, value) => { obj.first = value; } }, metadata: _metadata }, _first_initializers, _first_extraInitializers);
            __esDecorate(null, null, _second_decorators, { kind: "field", name: "second", static: false, private: false, access: { has: obj => "second" in obj, get: obj => obj.second, set: (obj, value) => { obj.second = value; } }, metadata: _metadata }, _second_initializers, _second_extraInitializers);
            __esDecorate(null, null, _member_decorators, { kind: "field", name: _a, static: false, private: false, access: { has: obj => _a in obj, get: obj => obj[_a], set: (obj, value) => { obj[_a] = value; } }, metadata: _metadata }, _member_initializers, _member_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        first = (__runInitializers(this, _instanceExtraInitializers), __runInitializers(this, _first_initializers, undefined));
        second = (__runInitializers(this, _first_extraInitializers), __runInitializers(this, _second_initializers, 2));
        [(_first_decorators = [exposed, after("x"), after("y")], _second_decorators = [after("z")], _member_decorators = [exposed], _a = __propKey(key))] = (__runInitializers(this, _second_extraInitializers), __runInitializers(this, _member_initializers, 9));
        run() { return 1; }
        #third_accessor_storage = (__runInitializers(this, _member_extraInitializers), __runInitializers(this, _third_initializers, 3));
        get third() { return this.#third_accessor_storage; }
        set third(value) { this.#third_accessor_storage = value; }
        constructor() {
            __runInitializers(this, _third_extraInitializers);
        }
    };
})();
const pair = new Pair();
const [first, made] = readers;
if (first && made) {
    console.log(first.name, first.get(pair), first.has(pair), first.has({}));
    first.set(pair, "set");
    console.log(pair.first);
    console.log(made.name, made.get(pair));
}
console.log(pair.run(), pair.third, pair.second);
console.log(log.join("; "));
export {};
