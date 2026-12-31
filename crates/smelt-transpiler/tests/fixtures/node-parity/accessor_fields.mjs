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
var __setFunctionName = (this && this.__setFunctionName) || function (f, name, prefix) {
    if (typeof name === "symbol") name = name.description ? "[".concat(name.description, "]") : "";
    return Object.defineProperty(f, "name", { configurable: true, value: prefix ? "".concat(prefix, " ", name) : name });
};
// `accessor` fields, decorated and not.
const log = [];
function logged(value, context) {
    const name = String(context.name);
    return {
        get() { log.push(`get ${name}`); return value.get.call(this); },
        set(v) { log.push(`set ${name} ${v}`); value.set.call(this, v); },
        init(v) { log.push(`init ${name} ${v}`); return v; },
    };
}
function doubled(value, _context) {
    return { get() { return value.get.call(this) * 2; } };
}
function onlyNoted(_value, context) { log.push(`${context.kind} ${String(context.name)} ${context.static}`); }
let Box = (() => {
    let _static_made_decorators;
    let _static_made_initializers = [];
    let _static_made_extraInitializers = [];
    let _size_decorators;
    let _size_initializers = [];
    let _size_extraInitializers = [];
    let _pair_decorators;
    let _pair_initializers = [];
    let _pair_extraInitializers = [];
    let _seen_decorators;
    let _seen_initializers = [];
    let _seen_extraInitializers = [];
    let _private_inner_decorators;
    let _private_inner_initializers = [];
    let _private_inner_extraInitializers = [];
    let _private_inner_descriptor;
    return class Box {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _size_decorators = [logged];
            _pair_decorators = [doubled, logged];
            _seen_decorators = [onlyNoted];
            _static_made_decorators = [logged];
            _private_inner_decorators = [logged];
            __esDecorate(this, null, _static_made_decorators, { kind: "accessor", name: "made", static: true, private: false, access: { has: obj => "made" in obj, get: obj => obj.made, set: (obj, value) => { obj.made = value; } }, metadata: _metadata }, _static_made_initializers, _static_made_extraInitializers);
            __esDecorate(this, null, _size_decorators, { kind: "accessor", name: "size", static: false, private: false, access: { has: obj => "size" in obj, get: obj => obj.size, set: (obj, value) => { obj.size = value; } }, metadata: _metadata }, _size_initializers, _size_extraInitializers);
            __esDecorate(this, null, _pair_decorators, { kind: "accessor", name: "pair", static: false, private: false, access: { has: obj => "pair" in obj, get: obj => obj.pair, set: (obj, value) => { obj.pair = value; } }, metadata: _metadata }, _pair_initializers, _pair_extraInitializers);
            __esDecorate(this, null, _seen_decorators, { kind: "accessor", name: "seen", static: false, private: false, access: { has: obj => "seen" in obj, get: obj => obj.seen, set: (obj, value) => { obj.seen = value; } }, metadata: _metadata }, _seen_initializers, _seen_extraInitializers);
            __esDecorate(this, _private_inner_descriptor = { get: __setFunctionName(function () { return this.#inner_accessor_storage; }, "#inner", "get"), set: __setFunctionName(function (value) { this.#inner_accessor_storage = value; }, "#inner", "set") }, _private_inner_decorators, { kind: "accessor", name: "#inner", static: false, private: true, access: { has: obj => #inner in obj, get: obj => obj.#inner, set: (obj, value) => { obj.#inner = value; } }, metadata: _metadata }, _private_inner_initializers, _private_inner_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        #plain_accessor_storage = 1;
        get plain() { return this.#plain_accessor_storage; }
        set plain(value) { this.#plain_accessor_storage = value; }
        static #shared_accessor_storage = "s";
        static get shared() { return Box.#shared_accessor_storage; }
        static set shared(value) { Box.#shared_accessor_storage = value; }
        #bare_accessor_storage;
        get bare() { return this.#bare_accessor_storage; }
        set bare(value) { this.#bare_accessor_storage = value; }
        #list_accessor_storage = [1];
        get list() { return this.#list_accessor_storage; }
        set list(value) { this.#list_accessor_storage = value; }
        #size_accessor_storage = __runInitializers(this, _size_initializers, 3);
        get size() { return this.#size_accessor_storage; }
        set size(value) { this.#size_accessor_storage = value; }
        #pair_accessor_storage = (__runInitializers(this, _size_extraInitializers), __runInitializers(this, _pair_initializers, 4));
        get pair() { return this.#pair_accessor_storage; }
        set pair(value) { this.#pair_accessor_storage = value; }
        #seen_accessor_storage = (__runInitializers(this, _pair_extraInitializers), __runInitializers(this, _seen_initializers, true));
        get seen() { return this.#seen_accessor_storage; }
        set seen(value) { this.#seen_accessor_storage = value; }
        static #made_accessor_storage = __runInitializers(this, _static_made_initializers, 5);
        static get made() { return Box.#made_accessor_storage; }
        static set made(value) { Box.#made_accessor_storage = value; }
        #inner_accessor_storage = (__runInitializers(this, _seen_extraInitializers), __runInitializers(this, _private_inner_initializers, 6));
        get #inner() { return _private_inner_descriptor.get.call(this); }
        set #inner(value) { return _private_inner_descriptor.set.call(this, value); }
        inner() { this.#inner += 1; return this.#inner; }
        constructor() {
            __runInitializers(this, _private_inner_extraInitializers);
        }
        static {
            __runInitializers(this, _static_made_extraInitializers);
        }
    };
})();
const box = new Box();
box.plain += 2;
Box.shared += "!";
box.list.push(2);
console.log(box.plain, Box.shared, box.bare, box.list.length);
box.bare = "now";
console.log(box.bare);
box.size = 8;
console.log(box.size, box.pair, box.seen);
box.pair = 7;
console.log(box.pair);
Box.made += 1;
console.log(Box.made, box.inner());
console.log("size" in box, Object.keys(box).length, new Box().size);
class Sub extends Box {
    more() { return this.size + this.pair; }
}
console.log(new Sub().more());
console.log(log.join("; "));
export {};
