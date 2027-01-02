# AnTT proofs of Smelt's provers

Some passes change the generated Rust because they proved something: that an index is in
range, that a `number` is an integer, that no object holds a property its type hides. [AnTT](https://github.com/anthropics/rattle), a proof
assistant, checks that the logic of those provers is right. The proofs are in `proofs/`.

```
scripts/check_proofs.py            # check everything, about 4 s
scripts/check_proofs.py --build    # the same, building AnTT first if this machine has none
```

The first build takes about 17 CPU-minutes (6 minutes on 4 cores) and 1 GB of disk while it runs.
The result stays in `~/.cache/smelt/antt/<commit>`, shared by all checkouts. On the shared
machine, run the build through the build semaphore. AnTT's commit is pinned as the tool `antt`
in `.github/compat/libraries.json`.

## When a change comes with a proof

Write or update a proof when the change alters **a rule that decides whether a fact holds**:

- how facts combine, join, widen, or are forgotten;
- what a guard, an assignment or a length says as a fact;
- a new abstract domain, or a new operation of one, such as `Interval::mul`;
- a new conclusion that codegen acts on.

No proof is needed for what can only lose an optimization (which candidates are tried, iteration
order, widening thresholds, round limits), for data structures and speed, or for lowering that
decides nothing. Those need tests.

Every such change, with or without a proof, adds the shared cases that would have caught a mistake
in it, a negative one included.

## What is proved

Everything below is about the **model** in `proofs/src`. For the bounds prover it is over exact
integers, for any number of variables. A fact is `x - y <= c`; variable 0 is the constant zero, so `x <= c` is `x - zero <= c`.

| Module | Rust it models | Theorems |
| --- | --- | --- |
| `Bound` | the bounds in a table | `path`: `x - y <= a` and `y - z <= b` give `x - z <= a + b` |
| `Closure` | closure of the table | `walk_sound`: the sum along any path is a true fact. `negative_cycle`: a negative cycle leaves no state. `close_exact`: `close` keeps exactly the same states. `contradiction_sound`: a negative diagonal after `close` leaves no state |
| `Forget` | the kill of a variable | `forget_sound`: what remains holds whatever the variable becomes. `forget_exact`: after closure, each state of what remains extends to a state of the whole table |
| `Complete` | (precision) | `nonempty`: a closed table with no negative diagonal has a state. `counterexample`: if the entry for `x`, `y` does not give `x - y <= c`, some state breaks it |
| `Fact` | guards, length facts | `guard_taken`, `guard_not_taken`: the facts on each edge of `<`, `<=`, `>`, `>=`, `==`, `!=`. `comparison_exact`: they say no less than the comparison, `!=` apart (see `Differ`). `nonnegative_fact`: `0 <= len` |
| `Differ` | `!=` where one side is known not to be larger | `differ_sound`: `a != b` with `a <= b` gives `a <= b - 1`, and nothing without it. `walked_proved`, `walked_unreachable`: what the answers after such steps mean |
| `Point` | what is known at a point | `step_sound`, `step_exact`: `x = c`, `x = y + c`, `x = x + c`, a new fact, a forgotten variable. `merge_sound`, `merge_best`: the join. `in_bounds_sound`: a yes means `0 <= i` and `i < len`. `constant_in_bounds_sound`: the same for a constant index |
| `Flow` | merges and loop heads | `loop_head`: facts true on entry that the body preserves hold at every iteration. `invariant`: the same for any control-flow graph, so for branches, nested loops and several back edges. What holds may be any property, so a place may forget what nothing reads after it (`Analysis::entering` in `integer_range.rs`). `ever`: the range of all values of a local holds at every place, beside what is known there |
| `Sum` | `x = y + d` for a bounded `d`, and `x = a + b`, `x = a - b` | `move_sound`, `sum_sound`, `difference_sound`: every state after the assignment is kept. No precision is claimed: a sum of two variables is not a difference bound |
| `Shrink` | `index_bounds/shrink.rs`: `x = a % b`, `Math.floor(a / b)`, `a >> k`, `a >>> k`, `a & b` | `limits_sound`: under the signs that `limits` asks for, the result is not negative and not above each operand it lists. `%` is JavaScript's, `&` that of machine integers of any width. `shr_gives`, `ushr_gives`, `and_gives`: JavaScript's operators are among the ones it is about. `shrink_sound`: every state after the assignment is kept. `cut_sound`: a cast to `i32` copies a value known to be an int32. No precision is claimed |
| `Halve` | `middle` in `index_bounds/shrink.rs`: `x = a + b >> 1` and `Math.floor((a + b) / 2)` | `halve_sound`: every state after the assignment is kept. Where `a - b <= g`, `x` is at most `b + floor(g / 2)` and at least `a + floor(-g / 2)`, so between `lo < hi` it is below `hi` |
| `Store` | the store rule of `Vars::store` | `store_keeps`, `constant_store_keeps`: a store that `in_bounds` allows changes the length of no list, whatever other names it has. `store_grows`: one at the length or past it always does |
| `Interval` | `Interval` in `integer_range.rs` | `add_sound`, `sub_sound`, `mul_sound`, `join_sound`, `widen_sound`, `new_sound`, `at_least_sound`, `at_most_sound`: the result holds every value it should |
| `Calls` | `Effect` in `list_borrow.rs`: what a call may do to its caller's lists | `covers_sound`: a summary that covers every body counts every write, however deep the calls go. `rounds_exact`: the rounds count nothing that no run does. `keeps_sound`, `writes_sound`: what each answer means. `walk_checks.rs` asks the same summary, counting writes to maps, sets, records and dicts, whether a loop leaves what it walks alone: it then steps over the storage itself, and a Python one drops its size check. Counting only the writes that can take a property away, it asks whether a `for...in` may skip the test that its key is still there |
| `Captures` | `reassigned_after` in `capture_paths.rs`: may a closure copy the variable it captures? | `copied_sound`: after `copied`, whatever the body runs next leaves the captured variable as it was. `older_kept`: a variable that has started anew leaves the older one alone. The body then gives its own up at its last read, as any other local (`GivenUp` in `flow_graph/liveness.rs`) |
| `Loan` | `loan.rs`: may a value read out of cells that others share, an element of a list or the value of a key in a `Map`, be read in place instead of copied? | `place_sound`: where the answer is `place`, no borrowed cell is written while the value may still be used, by the body, a call or code that runs while it waits, so nothing panics; and each holds what it held at the read. `used_held`: every use is at such a point. Which kinds of write end the loan is a parameter |
| `Compared` | `lists_only_compared` in `compared_lists.rs`: may a list read out of an erased array, or the lists of a dictionary read out of an erased object, hold copies of their elements? | `compared_sound`: where every statement between the conversion and the operation that reads the list only builds a value, the operation reads what the array held at the conversion. `dictionary_sound`: the same for the array at every key of a dictionary. `acting_differs`: one other statement is enough for the two to differ. That the statements the Rust lists as building write no list is tested, not proved |
| `Spread` | `spread_reads` in `list_borrow/spread_reads.rs` and `is_into_made` in `record_stores.rs`: may the object of a spread, `{ ...a, n: change() }`, be read after the later properties? | `late_sound`: where every store in between is into an object made since the spread, the object holds then what it held where the spread stands. `storing_differs`: one other store is enough for the two to differ. `own_sound`: an object that only the spread holds stays as it was, whatever runs. Which stores may reach the object, by its type, and that nothing else holds one (`Uses::is_own_copy`), are tested, not proved |
| `Int32` | `Int32Prover` in `int32.rs` of the TypeScript frontend | `add_sound`, `sub_sound`, `mul_sound`, `rem_sound`, `neg_sound`, `join_sound`, `and_sound`, `shr_sound`, `ushr_sound`, `larger_sound`, `smaller_sound` (`Math.max`, `Math.min`): the range holds what JavaScript's operator gives, which is whole and not `-0`. `exact_sound`: the same after rounding, up to 2^53. `store_sound`: a value whose range fits survives `as i32`. `counter_sound`: a variable that is only ever increased or decreased by one stays whole, and in the range that starts at its first value. `refine_sound`: where a test came out as `b`, each local, an `int32` or a counter, lies in the range the test leaves it |
| `Integers` | `Range` in `integer_range/arithmetic.rs` | On top of `Int32`: `quotient_sound`: the integer division is `Math.floor(a / b)` for `0 <= a < 2^53` and `b >= 1`. `imul_sound`, `shifted_left_sound`, `or_sound`, `xor_sound`, `shifted_right_sound`: the range holds what JavaScript gives. `imul_exact`, `shl_exact`: where the exact result is an int32, nothing wraps. `unsigned_form`: `(x & 4294967295) >> c` is `x >>> c` |
| `Copies` | `integer_range/allocated.rs`: which locals hold the same number, and what `new Array(n)` says of `n` | `copy_sound`, `forget_sound`, `merge_sound_left`, `merge_sound_right`: locals known to be equal are. `allocated_length`: once the allocation has returned, `n` is a whole number up to 2^32 - 1. `sum_same`, `difference_same`: a sum of `n` and a constant other than 0 is that of its length, for `-0` too |
| `Turns` | `callbacks` in `integer_range/callbacks.rs`: which callbacks get their index from a list operation alone, and what the parameter holds | `position_sound`: where the answer is `position`, every call gives a whole number from 0 to 2^32 - 2, never `-0`, whatever order the statements run in and however often. Nothing is said of the length the list has at the call, which the callback may have changed. `parameter_sound`: that range joined with what is known of the values the body assigns holds every value of the parameter. The Rust asks for more: each local that holds the closure is read once |
| `Chain` | `one_loop` in `list_chains.rs`: which list methods in a row are one loop, with no list in between | `one_loop_sound`: where the rule agrees, the methods one after the other and the one loop give the same answer, throw alike and leave the same world, what was printed in the same order included, for any list and any callbacks that do no more than their footprints say. The world is cells, by number: in the Rust the cells are kinds of storage and the variables closures share, and that no piece but the first writes the list walked is checked beside `one_loop`. A piece's footprint includes what its method reads of the callback's answer (`flatMap` reads the list). That a callback which shows nothing comes to its end, and how `footprint.rs` finds what a callback does, are not in the model |
| `Counted` | `integer_range/counters.rs`: a counter that nothing compares, bounded by how often its steps can run | `visits_of_sound`: where a clock steps one way on every turn and is between two numbers whenever it does, the head of the loop runs at most once more than there are numbers between them. `runs_of_sound`: in loops in loops these counts multiply. `stretched_sound`: what the rule claims of the counter is so at every point of every run, in doubles, whichever steps run and in what order. `before_sound`: where it is about to step there is room for that step. `down_is_up`: `c - d` is `c + -d`, for 0 too. The values, the length of a list that grows while it is walked and the end of a loop are any at run time. That the graph has the shape the rule asks for (a step on every turn, one way into each loop) is tested, not proved |
| `Exact` | `integer_range/related.rs`: ranges from bounds between `number`s that are only integers if those bounds hold | `stays_exact`: if every step makes an exact integer wherever the bounds hold, then no step of a machine that computes in doubles makes anything else, and the bounds hold all along |
| `View` | `absent_edges_refused` in `structural_views.rs`, `keep_undeclared` in `stray_storage.rs`, `read_kept_values` in `wide_reads.rs` | `answers_sound`: where a record is seen as one with a property the record does not declare, every object that gets there was built with a type that the property's type widens, if it had one, and whatever was written to it through a type since is of a type that fits: one of the two widens the other. Where code without a type may have written it, the view keeps the value. `loose_is_read`: a use that takes any value then reads the value the object holds, of whatever type. `narrow_reads_it`, `narrow_throws`: a use that needs the declared type gets such a value, or throws |
| `Handles` | `viewed_handles` and `built_handles` in `viewed_handles.rs`: which handles of a generic class are read as the object itself | `viewed_sound`: a place whose type no conversion ends at never holds a view. `built_sound`: nor does one that only gets objects built here, or what another such place holds. `record_sound`: so where the answer is `record_itself`, no run leaves a view in the place, whatever the order of its assignments. For `instance_writes` in `instance_writes.rs` and `find_in_instances` in `stray_storage.rs`, `written_sound`: where a property is not marked for the objects of an instantiation (`Holder<number>`), whatever handle the program writes it through (`Holder<unknown>`), the value is of a kind the property has there |
| `Tuples` | `Path` and `SharedTuples::reached` in `shared_tuples.rs`: which tuple types may be Rust tuples, which are copied where a JavaScript one is handed on | `value_sound`: where the answer is `value`, no write goes to a value of the type, however often and in whatever order the program has handed it on. `after_covers`, `append_covers`: a path that names only its first steps stands for everything further inside, and loses no value |
| `Keys` | `reached` in `missing_members.rs`, fed by `undefined_members.rs`: which required members that admit `undefined` a value can lack | `present_sound`: where the answer is no, every object seen at the member has the key, whatever types it was used at, asserted to or deleted through before. How the uses of a program are found is not in the model |
| `Generics` | `generic_decision.rs` with `type_param_seams.rs` and `argument_is_published` of `list_escape.rs`: which functions keep a type parameter as a Rust generic | `published_sound`: a function that keeps the list it is given, itself or through a call, is known to. `kept_sound`: where the last round found nothing, a container that is kept is never the copy a generic function handed on. `linked_needs`: a list, which is linked to the erased one and so never a copy, costs a function its parameter only where it asks what an item holds. `opaque`: no function left generic asks what an item holds. `plan_sound`: both, where the plan answers `generic`. `shrinks`, `loses`: a round only takes away, and takes one away unless it is the last |
| `TypeTests` | `type_tests.rs` in `smelt-hir`: a test of a value that its type decides, such as `isPromise(result)` for a `number` | `decide_sound`: where both ways through the test that the type leaves open give one answer, every value of the type gets it. `known_sound`: the same for each value the test makes on the way |
| `HeldValues` | `typed_locals` in `held_values.rs` of `smelt-hir`, and `MissingFlow` in `missing_flow.rs` of the Rust backend: which variables can hold a missing element (`items[i]` past the end), which is of no type. A variable that no path assigned is one more such definition (`unassigned_lets`, `starts_unset` in `missing_elements.rs`): it takes `read` | `held_sound`: a variable the answer is yes for holds a value of its type at every point of every run, whatever order the assignments run in and however often. `decide_held_sound`: so a decided test of a variable gives that answer for whatever it holds. `halves_sound`: the same where what the program leaves and what a function of its caller leaves are followed apart (`LeftBy`), each with its own definitions. `TypeTests.decide_sound` alone is about values that are of the type |
| `StoredParams` | `StoredKinds` in `stored_params.rs`, and `MissingFlow::holding`: a missing element is followed as one of its type parameter, and of each it can become (`MissingFlow::ways`), and stops at a variable whose type holds no value of that one, such as a record of functions that take or give one (`{ make?: (value: Date) => T }`) | `free_sound`: where the table of what each record stores finds no parameter, no value of the type has one in it, whatever arguments a record gives itself (`next: Nest<T[]>`). `ways_sound`: so a variable the flow does not reach as a `T` has no missing `T` in it, at every point of every run, whatever steps from one parameter to another the values on the way took. `apart_sound`: a new list and the `T[]` its items came from share nothing a missing element is put in, unless a `T` may be seen as another type (`is_seen_as_another`): by a bound (`T extends U[]`), a cast, a function called |
| `GivenValues` | `holds_given` in `given_values.rs`: a test of a parameter that no assignment to it can run before reads what the caller gave, so a missing element assigned later does not count for it | `given_sound`: where no block that leads to the one that asks assigns the variable, it holds there what the call gave, whatever ran before |
| `MissingAnswers` | `asks_a_missing_answer` in `missing_answers.rs` of `smelt-hir`: whether a call may answer an element that is not there | `answers_sound`: where the answer is no, whatever function the call finds answers a value of its result type, in every run. It joins `Called` (every function the call may reach is known) and `HeldValues` (nothing they return may be missing) |
| `Called` | `SlotFunctions::functions` in `slot_function_names.rs` and the groups of `untyped_fields.rs`: which functions a called or converted value can be | `known_sound`: at every read of a slot, a member, an answer, or what a local or a closure took from one earlier, whatever has run before, the function found is in the set, or the set is not known. `only_sound`: so where all of the set take the arguments as the call gives them, the function called does. It is what `class_receivers.rs` leaves the receiver of a static call out by: all of the set ask for none. `unknown_refused`: where the set is not known, the answer is no. `one_item_sound`: where all of the set are values of one generic function, so is the function found; a read that finds none is not spoken of, so an absent value stays absent. `open_sound`: an object that code without types has is open at every record type it is seen as |
| `Answer` | a whole query | `answer_proved`, `answer_unproved`, `answer_unreachable`: what each answer means |
| `Cycle` | `traced_components` in `cycle_collection.rs`: which types carry the cycle collector | `early_only`: references made while nothing points to their source never close a cycle. `plain_sound`: an object of a type the program answers `plain` is on no cycle of references. `late_closes`: a run with a late reference can make a cycle, so the model does not rule them all out |
| `Relate` | `Relation` in `relation.rs` of `smelt-hir`, `known_union` in `recursive_union.rs`, also for a declaration that is the one arm of its union or is closed with the ones it names, and `elements_may_agree` in `union_step.rs`: does one type that is part of itself relate to another (is one assignable to the other, are they one type, can one value be of both), when the question comes back to the same two types? | `relates_sound`: after a yes, which may rest on itself, the accepted pairs carry each other, and `depth_sound`: so the two types relate at every depth. `refused_sound`: a no has a finite reason, whatever was assumed around it. `never_both`: so each answer is the only right one. `carried_sound`: this holds after every question asked of one `Relation`, since a refused pair takes back what was accepted inside it |
| `Endless` | `find` in `endless_params.rs` of `smelt-hir`, with `edges_on_cycles` in `strong_components.rs`: which type parameters of records and classes have no end of instances (`interface Nest<T> { next?: Nest<T[]> }`), so that they are erased | `kept_ends`: from an instance of a parameter that is kept, each step to an instance it holds grows no more often than the parameter has others below it, so it needs finitely many. `erased_grows`: an erased one comes back to itself having grown as often as one likes, so nothing is erased that Rust could write out |
| `Default` | `fields_to_unset` and `settle_literals` in `smelt-mir`'s `unset_fields`: which class fields are options, and which are in the struct literal | `defaults_end`: when a field stays plain only if every record its default makes was finished earlier in the walk, the default of every record ends. `settled_stored`: a field stored on every way to the literal is stored in every state past it, so no default stands in for it |
| `Promised` | `with_loaded` in `absent_reads.rs`, `takes_namespace` in `module_graph.rs`: does a read through the namespace of a module that code asks for find what the module assigns? | `promised_sound`: where nothing imports the namespace itself, code that has it finds every binding assigned that evaluating the module assigns. `imported_early`: one import of it is enough to have it before. That the walk of the body finds what it assigns is tested, not proved |
| `Seen` | `seen_as` in `record_views.rs`: is an object seen at another record type one object there, though its properties hold records that are seen at others in turn? | `viewed_sound`: where the plan answers `viewed`, no chain of reads through the view, however long, comes to a property the object does not answer. So a type that holds itself may be taken for a view while it is asked, and nothing is copied at any depth |
| `Open` | `keep_open` and `store_open` in `stray_properties.rs`: may a read of a named property take what its field holds, when the type has an index signature beside it (`{ [k: string]: number \| string; count: number }`)? | `direct_sound`: where the answer is `direct`, every run leaves the property's value in the field, and it fits. `checked_sound`: a read that asks first gives what JavaScript's object holds, at the declared type, or throws. `place_sound`: whatever ran, the field and the value kept beside the record are together what the object holds, so no write is lost. `entry_sound`: with nothing beside the record, what the dictionary of the undeclared properties has under a key is the property, which `SmeltKeyed` (`keyed_record.rs`) relies on; `open_key_sound`: a key that is no declared name is there or nowhere; `named_key_sound`: a declared name is its field; `part_stays_open`: a write never puts a declared name there. `whole_sound`: a use that takes any value (`kept_reads.rs`) gets what the object holds and never throws; `either_sound`: it does so too when it takes the field's value of an object that keeps nothing for the property (`Rvalue::PropertyKept`), and `plain_sound`: that value is of the declared type; `wider_sound`: a slot of a wider type gets it where its type has the value, or throws; `fallback_sound` and `fallback_typed`: `o.v ?? other`, or a default, of a value read at the answer's type and the absences it replaces (`Uses::fallback_slots`) answers what JavaScript does, of the answer's type, and `default_keeps_null`: the two differ where a `null` is kept; `answer_sound`: an answer taken from the declared type (`typeof o.v`) is the value's own, because `asking_kept_properties` in `prepared.rs`, through `Crate::asking_values` in `krate.rs`, keeps it only for a `direct` read. A `TypedDict` (`typed_dicts.rs` of the Python front end) rests on `named_key_sound`, `open_key_sound` and `part_stays_open` with nothing beside the record: a declared key is its field and any other is in `smelt_rest`. `order_sound`: whatever keys were added and removed, `smelt_order` lists each key the fields say is there once, and no other, so its text and a loop agree with a read. `opens_sound`: a record whose signature holds exactly the property's type needs the question only where the program deletes by a key that may be the name (`OpenKeys::leave_stray`), since every other computed write then fits the field |
| `Names` | `of` in `untyped_names.rs`: which records' objects can have a name without a type, so that a write through `any` may put any value in their properties | `typed_sound`: where the names that meet are in one group, a property has one group whichever of the object's records it is read or written by, and what an untyped object holds is untyped, no object with a name outside the untyped group ever gets a name without a type, whatever the program did before. `marked_sound`: the same for the answer, which checks its groups. `wider_sound`, `wider_typed`: where the answer for a `Map` or `Set` type is no, nobody ever has such a container at another type, or at none, so the program needs no runtime for one seen wider. `one_name`: a `Map` whose type has no other `Map` type in its group never gets another, so only an entry set without a type can be foreign to it (`SeenContainers::foreign`) |
| `Plain` | `is_plain` and `marked_places` in `plain_text.rs`: can the first text of a `console` call hold a `%`, which makes it a format? | `plain_sound`: where the plan answers `printed`, the variable holds no `%` at any point of any run, whatever order the assignments run in and however often. `slice_taken`: a slice of a text holds no `%` of its own |
| `Added` | `Groups::settle_calls` in `added_properties.rs`: where is an object seen that code without its type adds a property to, or writes an entry of another type into (`foreign_dictionaries.rs`)? | `written_sound`: with the marks of the functions taken up to their callers first and down into the functions after, every place such an object is seen at is marked, whatever the calls hand on and give back. That the statements of one function join what they move is tested, not proved |
| `Variants` | `held_texts` and `holds_only` in `literal_variants.rs`, `Places` in `places.rs` and the `moves` lines of the op table: which variables, properties, list elements, map keys, parameters and results of a union of string literals may be a Rust enum | `variants_sound`: where the plan answers `variants`, whatever is stored there, under any other name it has, is one of the texts of its union, at every point of every run, for any run-time data and whatever order the statements run in and however often. `decide_sound`: the same for the texts the compiler finds. `grouped_sound`: the same for the groups of places it finds, where a place is a position in a type and a group is what holds the same storage. `line_covers`: what an operation such as `push` stores is among the definitions its line in the op table stands for. `taken_covers`: where a union is told apart, what is in an arm that enters the other type is among the definitions there. `viewed_follows`: an object that goes through a record that does not declare the property is still followed, however many records come before it. A text a program casts, reads from outside or writes through a wider type is not taken on trust: it makes the variable a string. `spelled_back`: an enum value gives its text back, and `same_variant`: two are the same exactly where the texts are, so `===`, `switch` and keys may use the enum |
| `TestedKeys` | `test_keys` in `lower/passes/tested_keys.rs` and `names_read_as` in `ty/bound_access.rs`: which calls may reach a body that reads `item[key]` only from the properties of one type | `picked_sound`: a body that matches only some properties reads at the name of one of them what the whole object has there. `tested_keys_sound`: where both bodies answer alike for each of the names, the call that tests its key answers as the erased body does for any text. `read_sound`: the two together, for a read. `untested_differs`: without the test the typed body can miss a property |
| `Presence` | `proves` in `narrowing.rs`: which test of an optional value shows that it is there, so that its payload may be taken | `rules_out_sound`: where the rule says so, the value is not that absent one. `rests_sound`: a value of an optional type, one of both absent values too, is there once each is ruled out, by one test (`proves_sound`) or several. A true `v instanceof C` or `Array.isArray(v)` shows it, a false one does not, and `typeof v === "object"` never does. `stored_sound`: nor is it after a store of a value whose type has no absent one. `Flow.invariant` is the way such a fact travels. `found_sound`, for `asserts_class` in `asserted_classes.rs`: after a true `v instanceof C` and no write of `v`, it is an instance of `C` and of each class above |
| `Moved` | `move_to_row` and `giving_back` in `py_wide.rs`: a dictionary with no static type that is read as a `TypedDict` leaves its entries in the struct and works on them there | `one_sound`: whatever is read and written, through either name, both find the entries CPython's one dictionary has, and a write that raises changes nothing. `row_sound`: the struct always holds a value of the declared type for each required key, so a typed read needs no check |
| `Installed` | when a call of a member added to a built-in's prototype needs no check: `early_reads` and `uninstalled_reads` in `module_graph.rs` | `installed_sound`: if `early` has every function named before the assignment, and what those name, then code that can call any other function finds the member. `direct_sound`: `decide` says `direct` only for such a function, in every run and at each point of it |
| `Receiver` | `Graph::clearing` in `this_channel/entered.rs`: which frames clear the channel that carries `this` to a call | `takes_its_own`: a function that reads `this` finds what the call that entered it supplied, a receiver (its own frame's, handed on, too) or none, whatever calls came before and however they ended. The sets the rule reads are not trusted: the theorem holds for any that `settled` accepts |
| `Rows` | `columns.rs` in `smelt-mir`: which lists of records are stored as one array for each field | `run_once`: no object is in two places of a list or two lists. `run_same`: each stored record is what JavaScript's object is, whatever is made, moved, dropped and written. `name_reads`: a name that holds the position of an element finds its object. `copy_reads`: a copy of an element answers every read as the object does, as long as nothing writes that object. Conditions 1 to 3 of [the rule](design/columns.md) are what makes a program such a run without a write; the split into fields itself is `soa-rs`'s and is trusted |
| `Requests` | `grows_from` and `embeds` in `instances.rs`: a body that asks for its own function at a type one asked for before is embedded in does not get it | `asking_ends`: every way of asking ends, whatever the bodies ask for. `taken_sound`: what the check takes is what the theorem calls taken |

`close`, `step`, `merge`, `implies`, `covers` and `answer` are programs. The theorems are about
those programs, and the shared cases run them.

There is no axiom and no hole. Notes on the edges:

- `Flow` checks a candidate and does not find one, so candidate selection, widening and iteration
  order need no trust. Nothing is proved about termination. A known trap: closing a table again
  after widening it can undo the widening for ever, so `Zone::widen` works on the table as it was
  before it was closed.
- `loop_head` takes a body that is one straight list of steps. `invariant` is the rule for the rest;
  it asks for a proof that each edge preserves the facts, which `run_sound` and `covers_sound` give.
- `mul` is ahead of the Rust, which has no `Interval::mul`. It is the hull of the four products of
  the ends, and unbounded unless all four ends are finite.

`Int32` is about JavaScript's numbers and not only about integers:

- A `Number` is whole and not `-0`, or `-0`, or anything else (a fraction, `NaN`, an infinity). A range
  holds only the first kind, so each theorem also says that the result is not `-0` or `NaN`.
- `+`, `-` and `*` round. The theorems hold for **every** rounding that leaves whole numbers up to 2^53
  alone, so they are true only because a range past 2^53 proves nothing. `Interval` drops the one end
  that is too large; `Int32` gives up the whole range, as the Rust does.
- The operands of `&`, `>>` and `>>>` may be any number: their theorems start from the 32 bits that
  `ToUint32` gives.
- A comparison with a number that is not whole may come out either way. That covers `NaN`, for which
  `a < b` is false and `a >= b` is not true.

`Integers` proves the rest of what `integer_range.rs` uses:

- `+`, `-`, `*`, `%`, `&` and `>>>` follow the rules of `Int32`, so they have no theorem here.
- `floor_exact` takes the double nearest `a / b` as a fraction, and asks two things of it: it is not below a
  whole number that `a / b` reaches, and it is above `a / b` by at most a part in 2^53. IEEE 754 gives both.
- A parameter needs no rule of its own. A call is an edge from the arguments to the parameters, and
  `Flow.invariant` holds for any graph.
| `Sharing` | the model of `sharing.rs` in `smelt-mir`: which values, and which fields of them, are handed on without a copy, and which elements of a shared list are read in place ([`sharing.md`](sharing.md)) | `shares_as_copies`, `reads_same`: a program whose answer has no clash on any path reads at every look what it reads when every site copies, whatever others write into the parts that `ends` names |
| `Settled` | `settled` in `sharing/check.rs`: the check of a whole answer | `settled_valid`: what it accepts has no clash on any path, whatever notes it is given. The notes of a block may leave out a reference that nothing uses from there on (`only`), and may say of one that it points anywhere inside a cell (`deep`), which ends the notes of `y = y.next` in a loop. `last_need`: where a reference is the last to need a part (`leaving`), nothing else reads the part later, so a local that cannot be a reference in the generated code takes it out |
| `Places` | what the paths of fields add to `Sharing` | `whole_valid`, `whole_reads_same`: a program that names whole variables only is asked what the model without paths asked, so what was proved for it still holds. `beside_owned`, `beside_lent`: parts beside each other are never in each other's way. `overlap_owned`, `overlap_lent`: a part and one inside it always are, whichever way round. `stored_unused`: after a store into a part nothing uses what was there. `lent_part_changed`, `lent_part_stored`, `lent_part_moved`, `moved_part_read`, `stored_through`, `moved_through`: without the clash named, a program that reads a wrong value would pass, for any two paths that overlap |
| `Fewest` | what a right answer costs at least | `at_least`: conflicts with no site in common add up, for any weights. `fewest`: an answer that costs as much is the cheapest of its class. `clash_stays`: a clash is there under every answer that makes the same choices |
| `Objects` | `object_equality.rs`: what Python's `==` says of two values of different types where one is an instance of a class, so that no erased copy of the two is compared | `pair_sound`: what the classes of two objects say of them is so, whatever their `__eq__` returns, whichever is asked first. `decide_sound`: so is the verdict on two slots, for any objects of the classes below theirs. `never` means unequal, `object` equal exactly when they are one object, and `asks` says nothing. `inside_sound`: the same in a container, where one object equals itself. `itself_sound`: an object held by handle equals itself by its own `==`, unless `may_differ_from_itself` says it may not, so a search of a list needs no other test |
| `Constant` | `ConstantTables::of` in `constant_tables.rs`: which module tables are a `match` | `table_answers`: where every variable that is given the table is only asked for a key, the table has at every moment what it had at the start, whatever the program does to other objects. `last_wins`: a key listed twice has its last value |
| `Unread` | `void_results.rs` in `smelt-ts-types`: may a program drop what its functions answer through a type that says `void`? | `quiet_sound`: functions whose returns give nothing, or what another of them answers, answer nothing, however they call each other. `unread_sound`: where every call of type `void` that is read runs such a function, the program shows the same without the answers. `reading_differs`: one other read is enough for the two to differ. Which calls are read, and that a name holds the function it was declared with, are tested, not proved |
| `Crossed` | what `for_each_erased_crossing` in `classify.rs` hands from one type to another, asked by `elements_crossing_from` in `list_links.rs`: which lists are taken out of erased values | `crosses_sound`: a value whose type is made of nothing erased gives up no erased array, and every list that is taken out of another value is recorded. `plan_sound`: the same for all that a program hands on |

## What stays trusted

The proofs do not show that the Rust is correct. Trusted are:

- **that the Rust does what the model does.** The shared cases test it; they do not prove it. The
  model's integers have no size: Rust must drop a fact whose sum overflows. To clamp a sum down to
  the largest `i64` would claim a bound that is not true;
- **the translation of MIR into facts**: which statement gives which fact, that a variable is an
  integer at all, that a length variable is the `Vec`'s length;
- **the kill rules**: that every statement that can change a value or a length forgets it, and that a store
  to an element changes no length;
- for `Handles`: that `sources`, the types of elements and fields, and the flows of `classify.rs` name every
  value that a place gets, a closure's assignments included; that a conversion between equal types makes no
  view, and a constructor none; that a type with a type parameter stands for every type of its class. A
  mistake there reads the placeholder of a view: a **wrong value**. And that `instance_writes` finds every write of
  a property, those in a method, a generic function or a closure at each type a call gives its parameters, and takes
  every instance where it cannot tell. A mistake there drops a value: a **lost value**;
- for `Tuples`: that `collect` finds every use that writes, compares or indexes and every flow, with one of its own
  for each tuple inside a value that is handed on; that a value made on the spot has no other holder; and the
  tuple types that stay Rust tuples although they are marked (`has_one_element_type`, `keep_exported`). A mistake
  there loses a write: a **wrong value**. Two types too deep to compare whole share every tuple of the program;
- for `Generics`: which operation reads into a value and which only moves it (`item_use.rs`), that an erased copy of a
  value answers a question about it as the value does (`generic_inspection.rs`), which places hold the erased value
  (`type_param_seams.rs`), and that a copy is written back when the call returns, so that only a
  function that keeps it can tell; and that a list and the erased list linked to it are one list (`list_links.rs`,
  `emitter/list_link.rs`). A mistake there loses a write: a **wrong value**. One container stands for all of a function's; the parameters of one function are decided one by one;
- for `Shrink`: that an operator between `FixedInt`s is Rust's own on integers that hold both operands, and that a
  dividend of `/` and a divisor are what `Integers.quotient_sound` asks for;
- for `Calls`: which operation writes a list, which names are the same list (a list only one frame names is also
  the callee's when the statement gives it to the call), and that a call the
  analysis cannot follow counts as one that writes everything (`HazardRoute`);
- for `Calls`, where `Effect` counts stores into records (`list_borrow/record_stores.rs`): a record's type
  stands for the list, and every call passes each type on unchanged, so `covers_sound` applies as it is.
  Trusted are which statement stores through which type, and which two types may be one object;
- **which records are untyped** (`untyped_records.rs`), and that the planned conversions are all by which
  an object keeps its identity;
- for `Installed`: that `module_references.rs` lists every function a statement or a body names, that a function is
  called only by code that was given it, and that a member with one assignment is never deleted (`prototype_members.rs`
  leaves the others to the prototype object). A mistake there calls a member that Node says is not there;
- for `Captures`: which statement assigns a variable or starts it anew, that the closure itself does not write it
  (that is another reason to share the cell);
- for `Copies`: that a `number` local which no closure captures changes only where a statement or a call defines it,
  and that `new Array(n)` checks `n` as `smelt_array_length` does;
- for `Exact`: that `related.rs` looks at every definition of every local the bounds are about (`check.rs` looks again);
- the control-flow graph, and that the facts are asked for at the right place;
- **for `Cycle`, the graph itself**: that every reference an object can hold has an edge between
  their types, and that an edge called early is only ever made while nothing points to its source
  (`cycle_collection/late_writes.rs`). A mistake there leaks memory; it never frees a live value;
- **for `Default`, what a default value makes**: that `walk_default` names every record the generated
  `Default` of a type builds (a missed one is a stack overflow), and that no read of `this` comes before
  the place `construction.rs` calls its first use;
- for `Seen`, how each property is answered: that `slots` in `structural_views/nested.rs` says `Stored` only where an
  accessor reads and writes the property itself, or the property holds an instance read as a class above; that a property
  that holds a union of records has a pair for every arm and every arm it enters (`held_records`); and that the program is given every view a property needs (`structural_views/nested.rs`). The bound
  on the number of pairs only ever answers `copied`;
- for `Endless`, the reading of the declarations: that every type an object holds is among those `Holder` lists, and that
  an argument is no larger than its parameter where it is a property of it or has its properties. One missed is a
  compiler that does not stop, one too many a parameter erased without need;
- for `Plain`, the reading of the program (`definitions.rs`): that every assignment, call, `return`, capture
  and global write that gives a variable a text is among its definitions, and which operand the characters of a result
  come from (`slice`, `trim`, `repeat`, `toUpperCase`, `join`, NFC and NFD add no `%` of their own; NFKC can, so it
  counts as a text from elsewhere, and so does everything that is not listed);
- for `Variants`, the reading of the program: that every assignment, call, `return`, capture, literal, spread and
  constructor that gives a place a text is among its definitions (`definitions.rs`, `definitions/operations.rs`), that a
  test finds what `definitions/tested_texts.rs` says, that an operation does what its `moves` line says (one without a
  line may do anything), and that wherever an object gets another type, `Places` is told so. That an object in an arm
  that `Mir::never_enters` names is not taken as the other type: the generated Rust asks the same function, and throws there.
  Whoever calls an exported function gives a parameter a value of its Rust type;
- for `Requests`, Kruskal's theorem: among endlessly many types made by finitely many constructors, one is embedded in
  a later one. The theorem takes it as its premise `Full`, so it is not an axiom. Also trusted: that a program has
  finitely many constructors (`same_label` counts a record the compiler made by the names of its fields), and that a
  record that holds itself is compared as embedded where the two are alike all the way round, which only ever refuses more.
  A mistake there is a compiler that does not stop; a use that gets no body of its own reaches the generic one;
- for `TestedKeys`: that the two bodies are made from one function and differ only in which properties they match, and that a key comes
  into a body only as an argument, in something an argument holds, or as what a callback answers (`takes_names`);
- for `TypeTests`: what each type says (`truth`, `member` and `is_kind`), which is a table in the model. It says nothing of a
  property an object type does not declare, as an object can hold more than its type. Also trusted: that reading a property
  it answers for runs no code and does not throw, and that a statement or expression it does not list ends the search;
- for `HeldValues`: which expressions give a value of their type (`gives_typed`) and which operations make a missing one
  (`missing_elements.rs`); that an argument is of the type of its parameter, and in `typed_locals` alone, which decides tests in a body
  made for the types of one call, that what a function given as one answers is of its type, called by the function or by a closure
  that captures it; that every assignment is among the
  definitions.
  `MissingFlow` leaves no flow out: an operation counts as passing on what it reads, and what it makes as sharing its parts with the
  containers it read, a new list or tuple too unless those are lists of bare values of a type parameter (`apart_sound`); a function whose body is not known as answering a
  missing value and leaving one in each container it is given, and an expression `gives_typed` does not name as one that may
  give one. A mistake there takes a branch for a value that is not there: a **wrong value**;
- for `MissingAnswers`: which expressions `returned` counts as there (one that makes a value, a comparison, a check that throws, a part of
  what the function was given and assigns no part of), any other counting as missing; and that `handed_out` has all a body gives its
  caller, what a generator yields included. A mistake is a **wrong value**, as for `HeldValues`;
- for `StoredParams`: that a record's declared fields are all an object of it has at that type, unless a class extends it; and that a
  function made in the body, or in a function it calls (`MissingFlow::receive`), is found in every variable it can be in, as one of those is not stopped at: what
  the function is called with is a definition of its parameter; and that the steps `W` of `ways_sound` are all there are: a bound, both
  ways (`U extends T`, `item is U`), a cast, an erased place, and a function called that takes one of them. A mistake is a **wrong
  value**, as for `HeldValues`;
- for `GivenValues`: that `FlowGraph::with_yields` has every edge of a body, those a throw takes included; that only an assignment or a
  closure that captures the variable changes it; and that a caller which gives a missing value is judged by what the function asks
  (`HeldMissing::is_asked_by`, which does not use the rule), and by what a function that one made asks (`HeldMissing::is_received`). A mistake is a **wrong value**, as for `HeldValues`;
- for `Presence`: that `null` and `undefined` pass no test for a class or for a runtime kind other than `typeof`'s `"object"`, which the
  generated test must answer so too, and which types have no absent value (`has_no_absence`). For `found`: that `is_class` accepts
  only classes whose instances are of the class asked about, and that every write is seen: `BranchFacts` drops what the body itself
  writes, and a variable a closure can write is never known;
- for `Called`, the facts: that `scan_body` and `scan_literals` see every statement that names the slot it stores into,
  that `untyped_records.rs` finds every record a value without a type can hold, and `for_each_value_flow_into_parts`
  every conversion of a record. The set of a member asks for no order and no class, so nothing is trusted about either.
  A store that a runtime function makes on its own counts as one without a type. That a captured local gets one value is
  `SharedLocals` and `single_write`: a second write that they miss would give the older function;
- for `Receiver`, the facts: that `BodyReader` exposes every value it puts where a call with a receiver could find it, that
  the operations of `called_plainly` install none and keep nothing, that `Runs::by` names every operation that runs code, and
  that a guard puts back what the channel held. A function of the runtime which resumes a body that is past its entry
  clears the channel itself; the untyped `next`, `return` and `throw` of a generator are the only ones. A function that the
  runtime keeps and calls later (a listener, a timer, a mock) was a value when it was given, so it takes or clears for itself,
  and an `async` body goes on from a frame that awaits, which clears, or from the event loop. A mistake there gives a function the `this` of
  an earlier call: a **wrong value**;
- for `Open`: that every write by a computed key, and every view, goes through the methods `live_view.rs` writes for the
  record (`smelt_field_set`), that `removed_keys` sees every operation that takes a property out of an object and
  `untyped_writes` every one that writes through a value of no static type, that
  those methods put a declared name in its field and any other key in the open part; and that
  `keyed_locals` hands the record itself only to operations on one entry; that `Uses::slots` (`wide_reads.rs`) calls a
  use one of any value only where the operation asks nothing of the type; and that the front end notes every answer it
  takes from the type of a property (`Body::note_typed_answer`). A mistake there loses a write or reads an old
  one: a **wrong value**. For a `TypedDict`: that every store of a key that may be missing goes through its `set_` method, every
  removal through `remove_`, and that a dictionary read from a value of no static type (`take_entries`) splits its keys
  the same way. `tests/python_parity/typed_dicts.rs` runs these against CPython;
- for `Names`: that `Walk` in `untyped_names.rs` lets the types meet in every place where a value goes from one to
  another. An operation it does not list lets all its values meet, so the trusted part is the list of those that keep
  none of their operands, what a call hands on, `Taken` (a value of which only the properties are taken), and that a
  value fresh from `JSON.parse` which is only moved has no second name (`fresh_values`). Also that a value of type `A`
  in a slot of type `A | B` is not read as a `B`: a test of the program tells them apart. A mistake there reads an old
  value: a **wrong value**. For containers: that `differs` in `untyped_names/containers.rs` compares a
  container's type wherever it goes, that a dictionary type never stands for a `Map` (`Names::see`), and that the op table's `moves` lines say what an operation does with one. A
  mistake there leaves out a runtime that the program calls: the generated crate **does not compile**, or a container
  is copied where it is seen wider: a **wrong value**;
- for `Moved`: that every access to the dictionary asks the struct first or takes the entries back (`js_map.rs`), and that
  `stores_through_a_wider_name` (`seen_at.rs`) finds every place where a dictionary may be read as a `TypedDict`,
  a call of the program's own code through a dynamic value included. In a program where it finds none the read makes a
  copy, so a place it misses loses a write: a **wrong value**;
- for `Int32`: the kill rule in `refinements` (a test narrows a local only while nothing else can write
  it: no other write under the test, the statement's own write at the same loop depth, no capture); that
  the walk visits every store; that a read of an `int32` slot gives an `int32`; the bounds of a string's
  length, `indexOf` and `Math.clz32`; that a list literal without a spread has as many items as it
  lists; the folding of constants, which `constant` does in `f64`; that IEEE 754 rounding leaves whole
  numbers up to 2^53 alone, and takes 2^53 + 1 back to 2^53 (`Sticks`);
- for `Int32`: that `int32_counter_steps` sees every write of a counter: it is declared once, no closure
  captures it, and each write in its body is `i + 1` or `i - 1`;
- for `Int32`: where an `int32` record may be used as one whose member is a `number`. Trusted are the
  table of what each container operation stores (`int32/containers.rs`), and that an `int32`
  record may be seen as one of `number` and not the reverse (`int32/records.rs`). The generated code makes
  the wider name a view of the same object. Trusted there is that a value the `int32` cannot hold is kept
  beside the object, and that a read at the `int32` type then throws and does not cut it. The *list*,
  map or set around such records is still a copy: a `push` through the wider name does not reach the
  other one. No number is cut by that, and nothing refuses it;
- for `Loan`: that the points of a body name every write a statement can make, with its kind, and every edge
  of a throw (what a call writes is `Calls`); that two cells of different kinds are different cells; and
  that the generated Rust gives the borrow back as soon as the value cannot be used any more;
- for `Sharing`: the translation of MIR into steps (`sharing/translate.rs`, the tables of [`sharing.md`](sharing.md)). A
  value that is taken for a handle and is none loses the difference between a write that others see and one
  that they do not: a **wrong value**. A statement that may write a list and is not said to (`Step::Ends`, from
  `list_borrow/list_writes.rs`) lets an element be read in place across the write: the program **stops with
  "already borrowed"**. That an answer the search calls the cheapest is so, where no
  conflicts certify it;
- for the containers that keep an `Enum`'s members (`parted_containers.rs`, no theorem): that the flows of `classify.rs`
  name every place a container goes to. A place it misses is a copy, where a write is lost. A library call is not one of
  them: it is given a container to read;
- for `Constant`: that `reads_past_lookups` takes every use of a variable that is no lookup for one that may write it or give it another
  name, a capture and a call's operation included; that an initializer of one literal of constants does nothing anybody can
  see; and that the generated `match` finds a key where the container would: a string by its UTF-16 units, a number by its
  whole value, `-0` as `0`, `NaN` and a fraction never. A mistake there reads an old value: a **wrong value**;
- for `Objects`: the class table (`class_mro`, `class_derives_from`), and what `OwnEquality::declared` says of each class.
  Which classes of Python's library are of which builtin kind (`ValueKind::of_library`), and that two of different
  kinds are never equal.
  The front end says of a written `__eq__` that it takes nothing for equal but related classes
  (`asks_only_relatives`), and marks a `TypedDict` and a named tuple. That a slot of a class type holds no object
  of a class that is not below it, a named tuple or an `IntEnum` included. A mistake there is a **wrong value**;
- for `Crossed`: that the type of a value that is handed on is the type of the place it was stored in (`stored_type`),
  that the parts of a type are its arguments, its children and the fields of its record, and that
  `for_each_value_flow_into_parts` names every place a value goes to. A value that goes from a union to one of its own
  arms, or back, is not taken apart (`is_arm_of`), so no list is taken out of it. Nor is one where the
  two types are the same once a type parameter of either stands for what the other has in its place
  (`is_an_instance_of`): what a body does with those is asked of each body (`elements_of_type_parameters`). A function is
  not proved: its parameters cross the other way (`Crossing::turned`), and the array of a rest parameter is new at each
  call, so only its items cross, both of which `tests/list_crossing_tests.rs` pins;
- **AnTT**: its kernel, its elaborator, and its native big-number arithmetic (the extension `nat`).
  It is a young tool, and its own documents list known ways to a false statement;
- that the statements say what we mean. Review them as you would a specification.

A wrong fact about an index still costs a panic and not a wrong value, since codegen keeps Rust's
checked `[]`. A wrong range in `Int32` costs a **wrong value**: the emitted `as i32` checks nothing.

## Shared cases

`proofs/cases/*.json` hold questions with their answers. AnTT runs the model on each, and the Rust
tests run the prover on the same files (`index_bounds/cases.rs`, `integer_range.rs`). The cases of `zones.json` that
only copy and forget are also put to the equalities of `integer_range/allocated.rs`. When either side changes its mind, its own check fails.

### `zones.json`

```json
{"name": "counter_step", "facts": [["i", "len", -1]], "then": [{"assign": ["i", "i", 1]}],
 "query": ["i", "len", 0], "answer": "proved"}
```

Start with nothing known, take in the `facts`, run the steps in `then` (optional), and ask the `query`.

- A fact or a query `[x, y, c]` is `x - y <= c`. Variables are names, and `"zero"` is the constant 0.
  Nothing else is implied: `len >= 0` is there only if a fact says so.
- A step is one of
  - `{"assume": [x, y, c]}`: the fact holds from here on;
  - `{"assign": [x, y, c]}`: `x = y + c`. `x = c` is `[x, "zero", c]`, and `x` may be `y`;
  - `{"forget": x}`: `x` now has some unknown value;
  - `{"guard": [a, op, b, taken]}`: the edge where `a op b` came out as `taken`. An operand is a
    variable, an integer, or `[variable, offset]`;
  - `{"make": [x, a, op, b]}`: `x = a op b` between machine integers, with `op` one of `%`, `/` (rounded),
    `>>` and `&`, and operands as in a guard;
  - `{"int32": [x, a]}`: `x` is the low 32 bits of `a`, read with their sign;
  - `{"middle": [x, a, b]}`: `x = a + b >> 1`.
- `"join": [{"facts": …, "then": …}, …]`, in place of `facts` and `then`, gives the paths that meet
  before the query.
- `answer`:
  - `"proved"`: the end can be reached, and the fact holds each time;
  - `"unproved"`: the end can be reached in a state where the fact is false. The exceptions are a
    `!=` guard, which gives a fact only where one side is known not to be larger, and `make`, `middle` and `int32`,
    which keep the bounds and not the exact result. An answer after one of them only says that the facts
    do not suffice;
  - `"unreachable"`: the facts contradict each other on every path.

By the theorems in `Answer`, exactly one answer is right for a case, however it is computed. So a
prover that answers `unproved` where the file says `proved` is not wrong, but it is less precise than
the design; and `proved` where the file says `unproved` is a bug.

Bounds reach the ends of `i64`. A sum that does not fit has to give no fact.

### `intervals.json`

`{"name", "op", "left", "right", "result"}`, with `op` one of `add`, `sub`, `join`, `widen`, `mul`.
An interval is `[lo, hi]`, and `null` is no bound on that side. `widen` widens `left` by `right`, and
has sorted `thresholds`. A Rust test skips `mul` until `Interval` has one.

### `cycles.json`

```json
{"name": "field_written_later", "components": [["node", "child"]],
 "edges": [["node", "child", "late"], ["child", "node", "early"]], "type": "node", "answer": "traced"}
```

- An edge `[a, b, when]` says that a value of type `a` can own one of type `b`. `"early"` means the
  reference is only made while nothing points to its `a` yet; `"late"` is every other one.
- `components` are the strongly connected components, each after the ones it leads to. A type is
  named in exactly one.
- `answer` for `type`: `"plain"`, no value of it can be on a cycle; `"traced"`, one may be; or
  `"malformed"`, the components are not in that order, so they decide nothing. The Rust
  test takes the components from the case; that the compiler computes the right ones is not checked
  here, but a wrong order gives `malformed`, and then every type is traced.

### `endless.json`

```json
{"name": "held_by_an_endless_one", "params": ["Nest", "Held"],
 "edges": [["Nest", "grows", "Nest"], ["Nest", "gives", "Held"]], "endless": ["Nest"]}
```

- `params`: the type parameters, each of an interface of that name.
- `edges`: `[from, step, to]`, an interface that holds another one. It gives it its own parameter (`"gives"`, `to<T>`) or a
  larger type (`"grows"`, `to<T[]>`).
- `endless`: those without an end of instances. One missing is a **compiler that does not stop**.

The Rust test is `the_endless_parameters_are_those_of_the_shared_cases` in `endless_params/tests.rs`.

### `relations.json`

```json
{"name": "taken_back_with_what_it_rests_on", "pairs": {"A-B": ["all", "C-D", false], "C-D": "A-B"},
 "asks": [["A-B", "refused"], ["C-D", "refused"]]}
```

- `pairs`: what each pair of types needs to relate: `true`, `false`, another pair, or `["all", x, y]` (every arm) and
  `["any", x, y]` (one of the arms) of such needs.
- `asks`: questions put to one `Relation`, one after the other, and the answers. `"relates"` for a pair that does not is a
  value read **as a type it is not**; `"refused"` for one that does refuses a program that is right.

The Rust test is `the_answers_are_those_of_the_shared_cases` in `relation.rs`.

### `defaults.json`

```json
{"name": "itself", "finished": ["node"], "fields": [["node", ["node"]]],
 "field": ["node", ["node"]], "answer": "option"}
```

- `fields` are the class fields whose default value makes records: the class, and those records.
- `finished` are the records in the order the walk finishes them. It starts at the class of the first
  field, and takes the fields in order.
- `answer` for `field`: `"plain"`, it is stored at its own type; `"option"`, it is an `Option`, because
  one of its records is not finished before its class. `"plain"` where the file says `"option"` is a
  default value without an end.

The Rust test walks the fields, and compares every field with `finished` too.

### `calls.json`

```json
{"name": "arguments_swapped", "functions": [[{"call": [1, [1, 0]]}], [{"write": 0}]], "ask": 0, "answer": "keeps"}
```

Function 0 is asked about. Every function takes the same number of lists, two in all of these.

- `{"write": k}` changes the list at position `k`; `{"call": [g, [a, b]]}` calls function `g` with the
  lists at `a` and `b`; `"closure"` runs a closure.
- `ask` is a position, or `"closure"`.
- `answer`: `"writes"` if some run does it, `"keeps"` if none does. On `"keeps"` codegen holds a borrow of
  the list, or of a captured variable for `"closure"`, across the call. So `"keeps"` where the file says
  `"writes"` is a panic in the program.

`list_borrow/call_cases.rs` turns each case into a TypeScript program and asks the analysis.

### `captures.json`

```json
{"name": "loop_with_its_own_variable", "blocks": [[[], [1]], [["other"], [2, 3]], [["start", "assign", "other"], [1]], [[], []]], "answer": "copied"}
```

A block is its steps and the blocks that may run next. The closure is made just before block 0.

- A step is `"assign"` (the variable changes), `"start"` (a declaration in a loop starts it anew), or
  `"other"`.
- `answer`: `"copied"` if the closure may hold the value the variable has now, `"shared"` if some path
  assigns the variable before it starts anew. `"copied"` where the file says `"shared"` is a **wrong value**.

The Rust test is `the_walk_answers_the_shared_cases` in `capture_paths.rs`.

### `loans.json`

```json
{"name": "a_loop_reads_it_anew", "ends": [0], "points": [[["read"], [1]], [["use"], [2]], [[{"write": [0]}], [0, 3]], [[], []]], "answer": "place"}
```

A point is what it does and the points that may run next, those of a throw included.

- `"read"` reads the value anew, `"use"` uses it, `"wait"` lets other code run, and `{"write": [k, ..]}` may
  write cells of these kinds.
- `ends`: the kinds of the cells that are borrowed, the variable the path starts from among them.
- `answer`: `"place"` if no point where the value may still be used writes one of them or waits, else
  `"copy"`. `"place"` where the file says `"copy"` is a **panic** in the program.

The Rust test is `the_loan_answers_the_shared_cases` in `loan.rs`.

### `seen.json`

```json
{"name": "holds_itself", "table": [["Cell", "Link", ["Cell", "Link"]]], "pair": ["Cell", "Link"], "answer": "viewed"}
```

- `table`: `[a, b, slot]`, a property of `b` and how an object of type `a` answers it: `"stored"`, `"apart"` when
  nothing does, or `[c, d]` when it holds a `c` that is read as a `d`. A property that holds a union of records has a
  row for each.
- `pair`: the object's type and the one it is seen as.
- `answer`: `"viewed"` if it is the same object there, `"copied"` if it is converted. `"viewed"` where the file says
  `"copied"` is Rust that does not compile, or a **wrong value**.

The Rust test is `the_records_seen_in_place_are_those_of_the_shared_cases` in `structural_view_tests.rs`.

### `plain.json`

```json
{"name": "grows", "definitions": [["x", {"text": ""}], ["x", {"both": ["x", {"text": "-"}]}]], "asked": "x", "answer": "printed"}
```

- `definitions`: `[variable, text]`, the assignments of the program, which run in any order. A text is
  `{"text": "..."}` as written, the name of a variable, `{"both": [a, b]}` for one after the other, `{"part": a}` for
  characters of it, or `null` for one from elsewhere.
- `asked`: the variable that is the first argument of the `console` call.
- `answer`: `"printed"` if it holds no `%`, `"formatted"` if it may. `"printed"` where the file says `"formatted"` is a
  **wrong value**.

The Rust test is `the_calls_that_print_are_those_of_the_shared_cases` in `plain_text/tests.rs`.

### `variants.json`

```json
{"name": "property_given_in_the_other", "unions": {"a.mode": ["fast", "slow"], "b.mode": ["fast", "slow"]},
 "definitions": [["a.mode", {"text": "fast"}], ["b.mode", null]], "views": [["a", "b"]], "asked": "a.mode", "answer": "text"}
```

- `unions`: the variables, each with the texts of its declared union. `a.mode` is a property of a record of its own.
- `definitions`: `[variable, text]`, the assignments of the program, which run in any order. A text is
  `{"text": "..."}` as written, the name of a variable, `{"tested": [...]}` for one from elsewhere that a test found to be
  one of these, or `null` for one from elsewhere.
- `views` (optional): two records that an object goes between.
- `answer`: `"variants"` if `asked` may be an enum of its union, `"text"` if it stays a string. `"variants"` where the file
  says `"text"` is a **wrong value**.

The Rust test is `the_enums_are_those_of_the_shared_cases` in `literal_variants/tests.rs`.

### `int32.json`

The Rust test is `the_prover_answers_the_shared_cases` in `int32/shared_cases.rs`. There are three kinds of case.

`{"name", "op", "left", "right", "result"}`, with `op` one of `add`, `sub`, `mul`, `rem`, `join`, `and`,
`larger`, `smaller`;
`neg` has no `right`, and `shr` and `ushr` have a `shift` in its place. A range is `[lo, hi]` with both
ends. `null` is a `number` of which nothing is known, a shift that is no constant, or a result that is
not proven.

`{"name", "op": "counter", "left", "up", "down", "result"}`: the range of a variable that starts in `left`,
where some write adds one (`up`) and some write takes one (`down`).

`{"name", "test", "taken", "local", "range"}`: the range that `local`, an `int32`, has where `test` came
out as `taken`. All of `int32` means that the test says nothing of it. `"before"` (optional) gives locals a range of
their own ahead of the test, `{"i": [0, 9007199254740992]}` for a counter. A test is one of

- `[op, a, b]`, with `op` one of `<`, `<=`, `>`, `>=`, `==`, `!=`. An operand is the name of an `int32`
  local, an integer, or the range (or `null`) of any other expression;
- `["&&", t, u]`, `["||", t, u]`, `["!", t]`, or `["?", t, u, v]` for `t ? u : v`, which is how a lowered
  `&&` or `||` can look;
- `true`, `false`, or `"opaque"`, a test the prover does not read.

### `integers.json`

`{"name", "op", "left", "right", "result"}`, with `op` one of `quotient`, `imul`, `or`, `xor`; `shifted_left`
and `shifted_right` have a `shift` in place of `right`. Ranges are as in `int32.json`. `result` is `null`
only for a `quotient` that is not proven. `or` and `xor` also have `bits`, the least number of bits that
covers both operands: the model takes it, and the Rust has to find it.

### `views.json`

```json
{"name": "built_with_another_type",
 "records": {"Own": ["number"], "Bare": null, "Slot": ["string"]},
 "views": [["Own", "Bare"], ["Bare", "Slot"]], "asked": ["Bare", "Slot"], "answer": "copy"}
```

- `records` gives each record's type for one property, as the list of its members (`string`, `number`,
  `boolean`), and `null` when the record does not declare it.
- `views` are the conversions of the program, from and to; `untyped` (optional) the records whose
  objects may hold anything there.
- `answer` says what the conversion `asked` is: a `"view"` of the same object, `"kept"` for a view that keeps
  a value of any type because code without a type may have written one, or a `"copy"`.

`structural_view_tests.rs` writes each case as a TypeScript program and asks the plan.

### `handles.json`

```json
{"name": "replaced_in_a_closure", "places": {"p": "number"},
 "gets": [["p", "new"], ["p", "erased", "closure"]], "ask": "p", "answer": "accessor"}
```

- `places` gives each variable's type argument.
- `gets` are the assignments: `"new"`, an object built here; the name of another place, which converts what it
  holds if that has another type; or `"erased"`, a value of type `unknown`. `"closure"` (optional) says that a
  closure makes it.
- `writes`, in place of `ask`: the variables whose property is written, at their own type.
- `answer`: `"record"` if the place never holds a view of an object of another type, `"accessor"` if it may.
  `"record"` where the file says `"accessor"` is a **wrong value**. With `writes`: `"beside"` if a property may be given
  a value of a kind that some instantiation does not have for it, `"field"` if not, and `"field"` for `"beside"` is a
  **lost value**.

`a_handle_is_read_and_written_as_its_proof_says` in `viewed_handle_tests.rs` writes each case as a TypeScript program.

### `tuples.json`

```json
{"name": "inside_a_list",
 "places": {"p": ["tuple", "number", "number"], "ps": ["list", ["tuple", "number", "number"]], "rows": "any", "one": "any"},
 "flows": [["p", "ps[0]"], ["ps", "rows"], ["rows[0]", "one"]], "writes": ["one"], "ask": "p", "answer": "shared"}
```

- `places` gives each variable's type: a TypeScript type, `["list", item]` or `["tuple", item, ..]`.
- `flows` are the assignments, from a place to a place. `ps[0]` on the right is the value in a new list.
- `writes` are the places an element is written into (`one[0] = ..`).
- `answer`: `"shared"` if a write may go to a value of the type of `ask`, else `"value"`. `"value"` where the file
  says `"shared"` is a **wrong value**.

`a_tuple_is_shared_as_its_proof_says` in `type_facts.rs` of `smelt-ts-types` writes each case as a TypeScript program.

### `keys.json`

```json
{"name": "past_a_plain_member", "members": ["R", "P", "T"], "plain": ["P"],
 "uses": [["R", "P"], ["P", "T"]], "unchecked": ["R"], "deleted": false, "lacked": ["R", "T"]}
```

- `members` are the declarations of one property name, each `tag: number | undefined`; those in `plain` (optional)
  are `tag: number`.
- `uses` are the types whose values are used at another, from and to; `unchecked` the ones an `any` value is used as;
  `deleted` says whether the program deletes the property from some object.
- `lacked` lists the members a value can be without. The model is asked about each that admits `undefined`.

`type_facts.rs` of `smelt-ts-types` writes each case as a TypeScript program and asks the checker's facts.

### `generics.json`

```json
{"name": "stored_three_calls_on",
 "does": {"f": [["g"]], "g": [["h"]], "h": ["push", ["k"]], "k": ["keep"]}, "ask": "f", "answer": "generic"}
```

- `container` is `"list"` (the default), which is linked to the erased list it is kept as, or `"set"`, which is copied there.
- `does` gives each function's steps with its container of `T`: `"read"` asks for the length, `"push"` adds an item it has,
  `"inspect"` reads what an item holds, `"keep"` stores it where its type is not known, and `["g"]` hands it to
  `g`.
- `answer`: `"generic"` if the type parameter of `ask` stays a Rust generic, else `"erased"`. `"generic"` where the file
  says `"erased"` is a **wrong value**.

`a_function_is_generic_as_its_proof_says` in `generic_decision_tests.rs` writes each case as a TypeScript program.

### `presence.json`

```json
{"name": "object_may_be_null", "absent": "null", "test": "object", "outcome": true, "answer": "unproved"}
```

- `absent`: the absent value of the optional's type, or `"both"`.
- `test`: `"instance"` (`v instanceof Map`), `"array"`, `"function"`, `"object"` (`typeof`), `"truth"`, `"is_null"` (`===`),
  `"loosely_null"` (`==`), or `["not", test]`. `outcome` is how it came out.
- `answer`: `"present"` if the value is there then, `"unproved"` if it may be absent. `"present"` where the file says
  `"unproved"` is a **panic in the program**.

The Rust test is `the_rule_answers_the_shared_cases` in `narrowing/tests.rs`.

### `found.json`

```json
{"name": "written_since", "steps": [["Error", true], "written"], "answer": "asserted"}
```

- `steps` is what a run does before it uses `v` as an `Error`: `[C, outcome]` is the test `v instanceof C` and how it came out,
  `"written"` an assignment of `v`, and `"called"` a call of a closure that assigns it.
- `answer`: `"found"` if `v` is an `Error` then, `"asserted"` if nothing shows it. `"found"` where the file says `"asserted"` loses
  the `cause` or the `stack` of a value that is no error, a **wrong value**.

The Rust test is `the_rule_answers_the_shared_cases` in `asserted_classes.rs`.

### `installed.json`

```json
{"name": "named_by_one_named_before", "functions": {"f": [], "g": ["f"]}, "run": ["g", "assign", "f"],
 "ask": "f", "answer": "checked"}
```

- `functions` gives the functions each function names, and `run` the program's top-level statements: one that names a
  function, or `"assign"`, which gives the prototype its member.
- `answer`: `"direct"` if the call of the member in `ask` needs no check, else `"checked"`. `"direct"` where the file
  says `"checked"` calls a member that is not there, where Node throws.

`a_member_is_checked_as_its_proof_says` in `node_parity/prototype_members.rs` writes each case as a TypeScript program.

### `requests.json`

```json
{"name": "list_of_itself", "asks": ["number", ["list", "number"]], "taken": 1}
```

- `asks`: the types one function is asked for at, each by the body made for the one before. A type is `"number"`,
  `"text"`, or a list of `"list"`, `"set"` or `"tuple"` and the types it holds.
- `taken`: how many are taken before the first that is not. More than the file says is a compiler that **may not
  stop**; fewer is a body less.

The Rust test is `requests_are_taken_as_the_shared_cases_say` in `instances/tests.rs` of `smelt-hir`.

### `type_tests.json`

```json
{"name": "both_ways_say_no", "of": "number",
 "test": {"choose": [{"not": "it"}, false, {"member": ["it", "then"]}]}, "answer": false}
```

- `definitions` say how `it` gets its value: `[variable, source]`, in any order and any number of times. A source is
  `"given"` (an argument), `"read"` (an element that may not be there), the name of a variable, or `{"either": [a, b]}`.
  Without them `it` is an argument.
- `of` is the type of the value: `"number"`, `"string"`, `"boolean"`, `"function"`, `"promise"`, `"list"`, `"undefined"`, or
  `"object"`, a type with one declared property.
- `test` is `"it"` (the value), `true`, `false`, or one of `{"member": [t, name]}`, `{"not": t}`, `{"kind": t}`
  (`typeof t === "function"`), `{"and": [a, b]}`, `{"or": [a, b]}`, `{"choose": [c, a, b]}` (`if (c) return a; return b;`)
  and `{"within": [t, b]}` (a call of a function that answers `b`, with `t`).
- `answer`: whether the result is truthy for every value of the type, or `null` where that is not decided. An answer
  where the file says `null` is a **wrong branch**.

`the_tests_decided_are_those_of_the_shared_cases` in `type_tests_tests.rs` writes each case as a TypeScript program.

### `called.json`

```json
{"name": "stored_with_another_slot", "facts": [["store", "say", "plain"], ["store", "tell", "counts"], ["keep", "say", "tell"]],
 "counting": ["counts"], "ask": {"slot": "say"}, "answer": "whole"}
```

- `facts`: `["store", slot, function]`, `["keep", slot, slot]` (the first gets what the second holds), `["other", slot]`
  (it gets a value that is not followed), `["untyped", slot]` (code without types can write it), `["method", slot, function]`,
  `["getter", slot, function]`, `["returns", function, function]`, `["unsaid", function]` (it returns a value that is not followed).
- `counting` names the functions that count their arguments.
- `ask` is `{"slot": s}`, `{"body": f}`, or `{"answer": ask}`: what a call of that gives.
- `answer`: `"typed"` if no function there can be one that counts, else `"whole"`. `"typed"` where the file says `"whole"` is
  a **wrong value**.

`emitter/slot_function_names/cases.rs` writes each case as a TypeScript program.

### `sharing.json`

`functions` hold a program: `params`, the names that `owns` lists as owners, and `blocks`, each with its
steps and the blocks that may come next. A step is

- `["fresh", x]`, a new value for `x`;
- `["change", p]`, `["store", p]`, `["look", p]`: a part changes in place, is replaced, or is read;
- `["site", s, y, p]` for `y = p`, and `["part", s, y, p]` where `y` takes what is behind the handle at `p`;
- `["ends", [s, ..]]`: what was taken at these sites from behind a handle may be written;
- `["call", f, [x, ..]]`, where `f` is the position of a function.

`p` is a name and the numbers of the fields on the way, `x.0.1`, or a name alone. `copies` are the sites that copy, and `answer` is `valid` or `clash`.

A case may say what the `fewest` copies cost, with `weights` for sites that do not cost 1 and
`conflicts`, sets of sites of which one has to copy, each with its amount. The Rust test tries every
answer, and asks both searches.

### `open.json`

```json
{"name": "a_computed_key_may_be_the_name", "open": true, "whole": false, "removes": false, "wide": false,
 "answer": "checked"}
```

- `open`: the type of the object has an index signature beside the named property.
- `whole`: the property is of the signature's type, so what a computed key writes fits it.
- `removes`: the program deletes by a key that may be the name.
- `wide`: some other view of the object may write the property at another type, or delete it; so may a write through a
  value of no static type (`OpenKeys::write_untyped`), unless what it stores is known to be of the property's type.
- `answer`: `"direct"` if a read of the property may take what its field holds, `"checked"` if it asks first whether
  a value is kept beside the record. `"direct"` where the file says `"checked"` is a **wrong value**.

The Rust test is `a_named_property_of_an_open_record_is_checked` in `stray_properties/tests.rs`.

### `constants.json`

```json
{"name": "has_another_name", "uses": ["asks", "shares"], "answer": "container"}
```

- `uses`: what a function does, in order: `"asks"` the table for a key, `"shares"` it by giving it to another variable,
  `"writes"` a key of it, or writes a key of another object (`"other_written"`).
- `answer`: `"match"` if the table may be a `match`, else `"container"`. `"match"` where the file says `"container"` is a
  **wrong value**.

The Rust test is `a_table_is_a_match_where_it_is_only_asked` in `constant_tables/tests.rs`.

### `names.json`

```json
{"name": "one_property_past_a_third", "records": {"A": {"f": "X"}, "B": {}, "C": {"f": "Y"}, "X": {}, "Y": {}},
 "meets": [["A", "B"], ["B", "C"]], "untyped": ["Y"], "marked": ["X", "Y"]}
```

- `records`: each record with its properties, and the record that is the type of each.
- `meets`: a value of the first goes to a slot of the second.
- `untyped`: the records a value of which goes to a slot without a type, or is asserted of a value without one.
- `marked`: those whose objects can have a name without a type. One that is missing is a **wrong value**.

The Rust test is `the_groups_are_those_of_the_proof` in `untyped_names/tests.rs`.

### `objects.json`

```json
{"name": "held_by_value", "classes": {"A": [], "B": ["A"]}, "by_value": ["A", "B"], "pair": ["A", "B"], "answer": "asks"}
```

- `classes` gives the bases of each class, where `int` and `tuple` make it an `IntEnum` or a named tuple.
- `says` gives the `__eq__` of its own, where it has one: `fields` (a dataclass), `relatives` (a written one that takes only
  related classes for equal), `written` (any other), or `int`, `tuple`, `dict` (an `IntEnum`, a named tuple, a `TypedDict`).
  What `relatives` declines in an `IntEnum` or a named tuple is left to the builtin type, so there it counts as `written`.
- `by_value` names the classes whose instances a slot holds by value.
- `pair`: the types of the two values, classes or `int`, `tuple`, `dict`.
- `answer`: `"never"` if no two such values are equal, `"object"` if they are when they are one object, else `"asks"`.
  Either of the first two where the file says `"asks"` is a **wrong value**.
- `slot`, in the place of `pair`: the type of one object. `answer` is then `"differs"` if an `__eq__` may say of it that it
  is not equal to itself, else `"itself"`. `"itself"` where the file says `"differs"` is a **wrong value**.

`tests/object_equality_tests.rs` writes each case as a Python program.

### `counted.json`

```json
{"name": "loops_multiply", "starts": [0, 0], "steps": [{"adds": [1, 1], "clocks": [[0, 3], [1, 2]]}], "result": [0, 15]}
```

What a counter can hold that is set to a number in `starts` and changed by `steps`. Each step adds a number in
`adds`, in loops whose clocks are in `clocks` before each of their steps, the outermost first. `result` is the
range of the counter, or `null` where it may pass 2^53. `integer_range/counters/tests.rs` runs the cases.

### `crossed.json`

```json
{"name": "a_list_in_a_record", "types": {"unknown": "erased", "numbers": {"list": "number"}, "Row": {"record": ["numbers"]}},
 "casts": [["unknown", "Row"]], "ask": "number", "answer": "linked"}
```

- `types`: `"erased"`, `{"list": item}`, `{"record": [part, ..]}` or `{"union": [part, ..]}`. A name that is not there is a type
  without parts.
- `casts`: the type of each value that is handed on, by a cast or by a plain assignment, and the type it gets there.
- `answer`: `"linked"` if a list of items of the type `ask` is taken out of an erased value, else `"copied"`. `"copied"` where the
  file says `"linked"` loses a write: a **wrong value**.

`tests/list_crossing_tests.rs` writes the types as a TypeScript program and adds to its MIR the casts, then the assignments.

## How to write one

1. Run `scripts/check_proofs.py --prepare`. It puts AnTT's library in `proofs/.antt`, writes
   `proofs/src/Cases.antt`, and prints the command that checks quickly, with a cache.
2. Write the model as a function that computes, close to the Rust, with the Rust name in a comment.
   Mark it `unfoldable pub`, and add it to the module's `runs`, so that the cases can run it.
3. State the theorem about that function. Say in words above it what it means for a run.
4. Leave holes (`?goal`) and fill them in, outside first. `antt check --allow-holes FILE` shows each
   goal. `omega linear` closes most goals about integers.
5. Add cases, negative ones too, then plant a defect in the model and see the check fail.
6. A new file needs a `pub mod` line in `proofs/src/Lib.antt`. The check fails without it.

AnTT has a [guide for agents](https://github.com/anthropics/rattle/blob/main/skills/antt/SKILL.md) and a
[primer](https://github.com/anthropics/rattle/blob/main/antt/docs/primer.md) on the language. Write no `axiom`; the check refuses one even if the project file allows it.

## CI

`.github/workflows/proofs.yml` runs the script when `proofs/`, the bounds prover, `integer_range.rs`,
`int32.rs`, `structural_views.rs`, `viewed_handles.rs`, `untyped_fields.rs`,
`untyped_names.rs`, `slot_function_names.rs`, `shared_tuples.rs`, the script or the pin changes. The Rust tests on the shared cases run in `ci.yml`. It builds AnTT from the pinned source, never from a downloaded binary,
and caches it by commit. A run whose cache entry is missing takes the build's 6 minutes or so on top.

Planted defects (2026-12-23, each restored after):

| Planted | Result |
| --- | --- |
| `path` with the bound `a + b - 1` | refused at `path` |
| a hole in `path`; a hole in a lemma nothing uses | refused, both |
| an axiom of `⊥`; the same, listed under `"axioms"` in the project file | refused, both |
| `relax` that reads the wrong entry of the second row | refused at `entry-relax` |
| `a < b` read as `a - b <= 0` | refused at `comparison_exact`, and 4 cases fail |
| `close` without its last pivot | refused at `close_exact` and `close_tight` |
| `forget` that clears only the row | refused at `forget_column` |
| a case with the wrong answer | refused at that case |
| a file that no `mod` line names | refused by name |
| an early reference that need not be fresh; one from an object to itself | refused at `ages`, both |
| `collection` that ignores late edges; one that does not check the order | cases fail, both |
| a wrong component lookup | refused at `plain_sound`'s lemma `split`, and a case fails |
| `answers` that asks what a record is seen as only for what widens; that skips the untyped records; that does not ask what it was built as; that closes the wrong set | refused at `answers_sound`, all four, and 1, 3, 1 and more cases fail |
| `covers_args` that asks for the callee's position and not the argument's (2026-12-24) | refused at `args_covered` |
| `a != b` that takes 2 off the bound; that adds a fact with nothing known; that swaps the two offsets (2026-12-24) | refused at `tightened_sound`, `tightened_sound`, `differ_sound`; cases fail for each |
| `constant_in_bounds` without `0 <= c`; with `c <= len` (2026-12-24) | refused at `constant_in_bounds_sound` |

In `Seen` (2026-12-24):

| Planted | Refused at | Cases |
| --- | --- | --- |
| a property of unlike types counts as answered | `viewed_sound` | 3 |
| the pair a held record needs, not looked at | `stays` | 0: the reads find it |
| no step from a pair to the ones its properties need, which is sound | none | 1 |

In `Plain` (2026-12-25):

| Planted | Refused at | Cases |
| --- | --- | --- |
| a text from elsewhere, a literal, or any variable counts as free | `free_sound`, all three | 6; 3; 4 |
| only the first half of a join is looked at | `free_sound` | 2 |
| a part of any text counts as free | `free_sound` | 2 |
| the set is not checked at the end | `plain_sound` | 0: enough rounds ran |
| only the first definition of a variable takes it out, which the check at the end makes sound | none | 2 |
| one round, which the check at the end makes sound | none | 1: `given_two_away_from_another`, added for it |

In `Variants` (2026-12-30):

| Planted | Refused at | Cases |
| --- | --- | --- |
| a text from elsewhere counts as one of the union | `gives_sound` | 0: the rounds find it |
| a tested text without what the test found | `gives_sound` | 0: the rounds find it |
| a read whose texts are not compared with the union | `fits_at` | 4 |
| a new object whose text is not checked | `made_fine` | 0: the rounds find it |
| a write under another name of the object, not counted | `written_fine` | 0: the rounds find it |
| an object handed on without its new name | `handed_fine` | 0: the rounds find it |
| an answer that is always `variants` | `variants_sound` | 11 |
| a hidden property that is asked for, and the slot before it is not | `viewed_follows` | 0 |
| two slots an object goes between that are not one group | `viewed_follows` | 0 |
| a line that stores its values at its first place only | `line_covers` | 0 |
| a line that leaves out what stands at the letter | `in_stored` | 0 |
| the arms of a union that enter a type, taken for those that do not | `taken_covers` | 0 |
| a hidden property that is seen nowhere | `viewed_follows` | 2 |
| groups that are found and not used | `grouped_sound` | 4 |

The same rule in Rust, with one mistake at a time (2026-12-30). Each was caught by the unit tests of
`literal_variants`, not by a proof, which is about the model:

| Planted in the Rust rule | Tests that fail |
| --- | --- |
| any text is dropped where a variable is read | 11 |
| a tested text brings in nothing | 2 |
| the records an object goes between are not joined | 3 |
| a class constructed as `new this(..)` is not seen | 1 |
| a property left unset is not seen | 1 |
| what a generic function answers is not looked at | 3 |

In `Endless` (2026-12-30). Only the cases see the last two, one of which changes no answer without saying so:

| Planted | Refused at | Cases |
| --- | --- | --- |
| an edge that does not grow counts as one | `erased_grows` | 6 |
| a growing edge that never comes back counts | `erased_grows` | 4 |
| the rank may stay the same along a growing edge | `bounded` | 0 |
| only the first edge is checked at the end | `judged` | 0 |
| the answer does not wait for the check at the end | `kept_ends` | 0 |
| nothing is erased | none | 7 |
| one step instead of as many as there are parameters, which the check at the end makes `unfinished` | none | 2 |

The part of it that follows texts inside other types (`places.rs`, `definitions/`), in the same way:

| Planted in the Rust rule | Tests that fail |
| --- | --- |
| what is in a container that anything may write to is taken to be known | 2 |
| what is in a list with two names is copied from one to the other | 1, added for it |
| a value that goes into one of another type is taken to be known there | 5 |
| a property that the other type of an object does not declare is taken to be known | 1 |
| a method that is called from outside the program is taken to be given known texts | 1 |
| a container handed to code that is not followed is taken to be unchanged | 2 |
| what an operation gives and none of its operands says is taken to be known | none: the front ends give each operand its type, so no program was found that gets there. It stays as the safe answer |
| an overriding method is not joined to the one it overrides | 1, added for it |
| an open type parameter leaves its uses as they were | 2 |
| tuples that `<` compares are not of one type | none in `literal_variants`; the program of `literal_unions_inside.py` does not compile |
| an object of a union may be taken as each of the others | 2 |
| an object of a union is taken as no other, also where it fits | 1 |
| a property with literal types does not tell the objects of a union apart | 1 |
| what a subclass adds is taken to be known in every object that is seen as it | 2 |
| a base constructor is taken to show the object to nobody (`only_stores`) | 1 |

In `Requests` (2026-12-27). What `embeds` says is not what the theorem is about, so only the cases see the first five:

| Planted | Refused at | Cases |
| --- | --- | --- |
| the constructor is not compared | none | 4 |
| the types beside a part are not looked at | none | 2 |
| a type is not looked for inside the larger one | none | 6 |
| no part of the larger one may be left out | none | 3 |
| what is taken is not remembered | none | 8 |
| only the last request is looked at | `taken_sound` | 1: `the_first_of_three` |
| the smaller and the larger swapped | `taken_sound` | 9 |
| `Full` with its second relation turned round | `ends_from` | 0: it is no program |

In `Shrink` and `Store` (2026-12-24):

| Planted | Refused at | Cases |
| --- | --- | --- |
| `%` of a dividend that may be negative; by a divisor that may be 0 | `limits_sound`, both | 2; 3 |
| `%` two below the divisor | `limits_sound` | 1 |
| `/` of a dividend that may be negative; by a divisor that may be 0 | `limits_sound`, both | 1; 1 |
| `>>` of a value that may be negative | `limits_sound` | 1 |
| `&` with a mask that may be negative | `limits_sound` | 4 |
| `at_least` with the sign of the offset swapped | `at_least_sound` | 16 |
| a limit on `x` itself, applied after `x` changed | `tighten_sound` | 0, so `mask_of_itself_and_one_less_is_reached` was added |
| a result above 0 | `below_sound` | 2 |
| `x` not taken first among the limits, which is sound | `own_first_sound`, a lemma about the order | 2 |
| a cast of a value that may be below `int32`; of one that may be one above it | `cut_sound`, both | 1; 1 |
| a store at `i <= len` that changes no length | `longer_same`, `store_grows` | 0: the unit tests cover it |

And in the Rust of `shrink.rs`, `zone.rs`, `transfer.rs` and `flow.rs`, where only the shared cases and the unit
tests can see it. "Seen by" names what failed; the last four were seen by nothing, and each got the unit test named.

| Planted | Seen by |
| --- | --- |
| `%`, and `/`, of a dividend that may be negative; both by a divisor that may be 0 | shared cases, all three |
| `>>` of a value that may be negative | shared cases |
| `%` up to the divisor; `&` with a mask that may be negative; `at_least` with the sign swapped; a result above 0 | shared cases and unit tests, all four |
| a limit on `x` itself, applied after `x` changed; `x` not taken first among the limits | shared cases, both |
| a cast that is always a copy; `i32::MAX` one too high | shared cases, both |
| an index, and a constant index, up to the length | unit tests, both |
| a store that never forgets a length | unit tests |
| a store whose own value resizes the list, not looked at; one asked before that value | `store_whose_own_value_resizes_the_list_stays_total`, both |
| the length of a list made with a negative length, taken as that length | `list_made_with_another_length_stays_total`, one more program |
| a temporary that holds any `number`, taken as an integer | `length_less_an_unproven_number_bounds_nothing` |

In `Int32` (2026-12-23). "Cases" is how many shared cases fail as well.

| Planted | Refused at | Cases |
| --- | --- | --- |
| no check against 2^53 | `exact_sound` | 3 |
| `+` with the wrong end | `add_sound` | 1 |
| `-` whose ends do not cross | `sub_sound` | 2 |
| `*` that looks for a zero in the left factor only | `product_not_negative_zero` | 1 |
| `*` whose lowest product is of like ends only | `mul_sound` | 2 |
| `%` of a dividend that may be negative; by a divisor that may be 0 | `rem_sound`, both | 1; 1 |
| `-x` of a range with 0 | `neg_sound` | 2 |
| the join with the top of one arm | `join_sound` | 0, so `join_overlapping` was added |
| the sign bit read one too late | `signed_range` | 0 |
| `ToUint32` that does not cut to 32 bits | `bits_lt`, and so `to_int32_range` | 0 |
| `&` with a mask that may be negative; with one past `int32` | `mask_sound`, both, and so `and_sound` | 1; 1 |
| `&` of two masks with the wider bound, which is sound | none | 1 |
| `>>` by a count that is not taken modulo 32 | `shr_sound` | 2 |
| `>>>` whose top is 2^31 - 1 | `ushr_sound` | 3 |
| a store that accepts up to 2^32 - 1 | `store_sound` | 0; the frontend's store tests cover it |
| narrowing with the wrong end of the bound | `meet_sound` | 23 |
| `<` with the least of its bound; `<=` read as `<` | `limit_sound`, both | 3; 6 |
| a comparison not taken, read as taken | `refine_sound` | 9 |
| the right side of a comparison, read as the left | `refine_sound` | 4 |
| `&&` that narrows when false; `\|\|` when true | `refine_sound`, both | 1; 1 |
| `!` ignored | `refine_sound` | 2 |
| `t ? u : v` read as `&&` when `v` is no constant | `refine_sound` | 3 |
| `Math.max` with the smaller of the high ends | `larger_sound` | 3 |
| `Math.min` with the larger of the low ends | `smaller_sound` | 2 |
| a counter that goes up and keeps its high end; one that goes down and keeps its low end | `counter_sound`, both | 2; 2 |
| a counter whose directions are swapped | `counter_sound` | 2 |
| a counter read as an `int32` before the test | `sides_sound`, `known_sound` | 1 |
| narrowing that starts from the ends of `int32` | none: the theorem then speaks of `int32` locals only | 3 |

And in the Rust of `Int32Prover`, where only the shared cases and the frontend's tests can see it:

| Planted | Shared cases that fail | Other tests that fail |
| --- | --- | --- |
| `%` of a dividend that may be negative | 1 | 0 |
| `\|\|` that narrows when true | 1 | 0 |
| `<` read as `<=` | 7 | 2 |
| a range past 2^53 at one end | 3 | 1 |

In `Integers` (2026-12-23). Each was refused by the theorem named and by at least one shared case.

| Planted | Refused at |
| --- | --- |
| a quotient whose ends do not cross; of a dividend of 2^53; of a negative one; by a divisor of 0 | `quotient_sound`, all four |
| `Math.imul` and `<<` that never wrap | `unwrapped_sound` |
| `<<` by a count that is not taken modulo 32 | `shifted_left_sound` |
| <code>\|</code> of a negative operand; with the top of the wider operand; up to 2^32 - 1 | `either_sound`, all three |
| `>>` by an unknown count that keeps the ends | `shifted_right_sound` |

In `Handles` (2026-12-25). Each was refused by the theorem named and by at least one shared case.

| Planted | Refused at |
| --- | --- |
| a copy that always counts as built here | `built_sound` |
| a copy between two types that converts nothing | `viewed_sound` |
| an answer that is always `record_itself` | `record_sound` |

For what is written through a handle (2026-12-31). Refused by the lemma under `written_sound`, or by it:

| Planted | Refused at |
| --- | --- |
| only the first write of the program counts | `unmarked` |
| a write counts through a handle that no conversion ends at, and not through the others | `unmarked`, and a shared case |
| every handle counts as one that only holds what is built here | `written_sound`, and a shared case |

And in the Rust, by the shared cases: a copy that always counts as built (6 cases), and an assignment in a closure
of a closure that is not seen (2).

In `Counted` (2027-01-01). Each was refused by the theorem or lemma named; those marked `*` by a shared case too.

| Planted | Refused at |
| --- | --- |
| a head that runs no more often than its clock steps `*` | `visits_of_sound` |
| a step that counts by its smallest amount upwards `*` | `step_above` |
| steps down that do not count `*` | `step_below` |
| a range past 2^53 `*` | `stretched_sound` |
| loops in loops that do not multiply `*` | `product_nonneg` |
| a clock that may stand still | `seen` |

In `Tuples` (2026-12-25). Each was refused by the theorem named; those marked `*` by a shared case too.

| Planted | Refused at |
| --- | --- |
| a path that stops at its last named step instead of standing for everything further inside | `short_covers` |
| a write further inside than a place names, taken for one that is not inside it | `after_covers` |
| an element at a known position that no unknown position can be | `meets_at` |
| holders found from the writes over the flows, without the check that no flow leads to another | `value_sound` |
| `*` a write to a place that says nothing of the tuple stored there | `back_sound` |
| `*` an answer that is always `value` | `value_sound` |

And in the Rust: a fifth step that is dropped, and a value further inside than the path names that is not found
(`inside_what_is_five_steps_inside` each); a type without an end that is not given up on
(`a_type_without_an_end_shares_every_tuple`).

In `Generics` (2026-12-26). Each was refused by the theorem named.

| Planted | Refused at | Cases |
| --- | --- | --- |
| a function that stores its list stays generic | `kept_sound` | 5 |
| one that asks what an item holds stays generic | `opaque` | 2 |
| a call that would copy the list is not looked at | `kept_sound` | 5 |
| a call to a function that keeps the list, not counted as keeping it | `published_sound` | 4 |
| a call that would copy a set is not looked at | `kept_sound` | 5 |
| a set counts as linked where it is stored | `kept_sound` | 5 |
| a function that stores a linked list is erased | `linked_needs` | 1 |
| a call that counts only while its callee is generic | `kept_sound` | 0: the first round judges it all the same |

In `Promised` (2026-12-27): an answer that is yes though something imports the namespace is refused at
`promised_sound`. In the Rust, `a_namespace_an_import_hands_out_early_proves_nothing` sees it.

In `Called` (2026-12-27). Each was refused by the theorem named.

| Planted | Refused at | Cases |
| --- | --- | --- |
| a store without a type is ignored | `slot_has` | 3 |
| a stored value that is not followed is ignored | `slot_has` | 1 |
| what another slot holds counts as nothing new | `kept` | 1 |
| a getter is ignored | `known_sound` | 2 |
| a method of a subclass is ignored | `known_sound` | 2 |
| a return that is not followed is ignored | `returned_has` | 1 |
| a set that is not known is taken as empty | `joined_left`, `joined_right` | 6 |
| only the first of two sets is kept | `joined_left`, `joined_right` | 6 |
| only the first called function's answers count | `all_returned_has` | 1 |
| yes where the set is not known | `only_sound` | 6 |
| what a closure captured is taken as no function (2026-12-29) | `known_sound` | 3 |
| only the first untyped record opens its group; a group that is the record alone | `in_open`, both | 0: the cases are about one slot, `counted_calls_tests.rs` has the groups |

In `Sharing` and `Settled` (2026-12-28). Each was refused by the theorem named; the number is of shared cases that
fail too.

| Planted | Refused at | Cases |
| --- | --- | --- |
| a value may be changed through a reference | `stores_apart`, `changes_own` | 1 |
| a move does not look for later uses | `stores_apart`, `holds_apart`, `moves_apart` | 5 |
| a move out of a reference | `stores_apart`, `holds_apart`, `moves_apart` | 2 |
| an argument given twice is not seen | `given_away` | 2 |
| a temporary filled again while it is read | `stores_apart`, `holds_apart`, `moves_apart` | 1 |
| a reference to a reference points to its variable | `covers_turned` | 2 |
| the notes of the next block need not follow | `arrived` | 0: the notes of the cases are the least ones |
| they may leave out the references that are used, not the others | `points_only` | 0: the same |
| `Sharing`: a reference is read at its own variable | `read_noted`, `at_lent`, `covers_turned` | not counted |

And in the Rust of `check.rs`: the first six fail the shared cases, and all but the temporary fail the random programs
of `decide_tests.rs` too. Notes that do not follow, of the references or of the later uses, are refused by
`check/notes_tests.rs`, which hands the check notes that say too little.

With the paths of fields (2026-12-29):

| Planted | Refused at | Cases |
| --- | --- | --- |
| a note that stands for all inside a cell goes on one field further | `reaches` | 1 |
| a note of one cell taken for one of all inside it | `noted_by` | 0: the notes of the cases are the least ones |
| the site of a guard ignored between two notes | `stood` | 0: the same |
| the notes keep no name | `noted_only` | 0: the same |
| a reference needs only what is around its cell, not what is inside | `resting_noted` | 4 |
| a part that is used is found only from above | `hits_by` | 2 |
| what is left out of a use asked at the wrong path | `hits_by` | 0: no path left out is around the region, so the two paths ask the same |
| the use of what is around a stored part left out | `used_now` | 2 |
| what is around a stored part used with all that is in it | `around_has` | 8 |
| a note of a path alone taken for one of all further in | `noted_in` | 0: the notes of the cases are the least ones |
| `Sharing`: a store uses what lies beside the part too | `used_now`, `stored_in_moved` | not counted |
| a store into a part ends the use of the whole | `used_later` | 1 |
| a store into a part not checked | `stores_apart` | 2 |
| a store through a reference | `alters_own` | 1 |
| a move of a part asked of the whole variable | `moves_apart` | 12 |
| `Sharing`: a guard does not need what is inside the cell it was taken from | `guarded`, `rests_covers` | 1 |
| `Sharing`: a store into a part ends the use of every part | `not_store`, `used_later` | not counted |
| `Sharing`: everything inside a cell is inside every other | `covered_at` | 5 |

In `Moved` (2026-12-29):

| Planted | Refused at |
| --- | --- |
| a write the struct cannot hold is kept; it takes the entries back out of the struct; every write through the dictionary is dropped | `given_content`, all three |
| the read does not look at the entries | `take_content` |
| nothing counts as refused | `given_content` |

In `Open` (2026-12-27). Each was refused by the theorem named.

| Planted | Refused at |
| --- | --- |
| a plan that forgets the index signature; one that forgets the other views | `direct_sound`, both |
| a value kept beside the record read as if the field held it | `checked_sound` |
| a value the field cannot hold that is dropped | `place_sound` |
| the open part or the fields asked before the values kept beside the record | `entry_sound`, `open_key_sound`, `named_key_sound` |
| the open part taken for the answer under a declared name too | `open_key_sound` |
| the field taken for the answer under any key | `named_key_sound` |
| a declared name written to the open part | `part_stays_open` |
| a use of any value that asks first | `whole_sound` |
| a wider slot that takes every value | `wider_sound` |
| the declared type answering for a value kept beside the record | `answer_sound` |
| a removal that leaves the key listed; one that takes out every other listing too | `count_removed`, both |
| a key added and not listed; one listed again when it is there already | `order_sound`, both |

In which records `Open` asks about (2026-12-29). Each was refused by `opens_sound` or the lemma beside it, and by a shared case.

| Planted |
| --- |
| a delete is ignored where the property is of the signature's type |
| the signature's type is ignored; it counts only where the program deletes |

And in the Rust, where the fixtures see it:

| Planted | Seen by |
| --- | --- |
| a delete by a computed key leaves nothing (`OpenKeys::remove`) | `open_field_removed` |
| a write through a value of no static type always fits (`OpenKeys::write_untyped`) | `open_field_untyped` |
| what the signature holds always fits (`OpenKeys::hold`) | `open_classes` |
| a declared name taken as none, in a read; in a write | `open_classes`, `open_records`, both |
| `Object.assign` that writes the declared names only | `open_field_written`, `open_field_untyped` |
| `Object.assign` of a literal that something else holds writes only what it states, or writes every key (`copied_entries`) | unit test `an_assigned_literal_writes_its_own_entries` |

In `Names` (2026-12-29):

| Planted | Refused at | Cases |
| --- | --- | --- |
| two names that meet are not asked to be one group | `meet` | |
| a name that lost its type is not asked to be marked | `lost` | |
| what a marked record holds is not asked to be marked | `inner` | |
| one property of two records of a group is two places | `one` | |
| the same, for records that do not meet each other but a third | `place` | |
| the answer is always "never"; it is given without the check | `marked_sound`, both | 10; none |
| the groups are found without the types of a shared property | | 3 |
| the groups are found without what a record holds | | `what_it_holds` |
| `wider` does not ask for a name without a type (2026-12-31) | `wider_sound`, `wider_typed` | 1 |
| `wider` does not ask for another name in the group | `wider_sound`, `wider_typed` | 2 |
| `wider` asks the groups as they were before anything met | `wider_sound` | 2 |

And in the Rust (2026-12-30), where the programs of `untyped_names/tests.rs` or a fixture see it:

| Planted | Seen by |
| --- | --- |
| a type parameter names nothing | "a type parameter", "two type parameters" |
| two types that meet stay apart | "a second record", "a third record" and 4 more; shared cases |
| a parsed value that was handed on before still counts as one nobody else names | "a parsed value that is taken twice" |
| the parameters of a method are not among its record's properties | "a method of a class" |
| an operation that is not known lets nothing meet | "the value it came from" and at least 5 more |
| one property of two records is two places | "one property at two records", "a method of a class"; shared cases |
| a dictionary does not give its type to every property | "a property of a record and of a dictionary" |
| what a record holds is not marked with it | "what holds it"; shared cases |
| the parts of a tuple meet only as a whole | "a tuple the other way round" |
| a class and the one it extends are two groups | "a class that another extends" |
| a thrown value keeps its type | "a thrown value" |
| a computed key names no property (`OpenKeys::names`) | `untyped_writes`, `open_records` |
| a value of no known type always fits (`OpenKeys::write_untyped`) | `assigned_through_any` |
| a `Map` or `Set` beside others in an operation is not asked about (2027-01-01) | "one put into an untyped entry", "one pushed to a list", "one that an operation nobody described gives" |
| a container that goes to a slot of another type is not compared | "an argument", "a wider entry type" and 16 more; shared cases |
| an operation nobody described leaves a container its type | "one that an operation nobody described gives" |
| a union that is no enum leaves a container its type | "one in a union with a function of a value that may be absent" |
| a property that holds nothing but a container is left out of its record | "a property at two records" |
| what an object without a type holds is not asked about | "an object that holds one" and others |

A closure that goes to a slot of another function type meets it too. No test of codegen has
one there, so nothing sees that condition planted.

Planted defects in `Loan` (2026-12-29, each restored after):

| Planted | Refused at | Cases that fail |
| --- | --- | --- |
| a wait let off | `unwritten` | 2 |
| only a point that uses the value counts | `came_live` | 11 |
| a read that does not start the value anew, which is sound | `used_held` | 3 |
| only the first of the next points | `next_live` | 2 |
| only the first kind a point writes | `not_ended` | 1 |
| the test of the kind turned round | `not_ended` | 11 |
| `live` not checked | `at_point` | 0 |
| always `place` | `place_sound` | 12 |
| a use not counted | `came_live` | 12 |

Planted defects in `Receiver` (2026-12-30, each restored after). The last two are in the Rust:

| Planted | Refused at |
| --- | --- |
| what enters a wrapper does not enter its item | `after_wrapper` |
| what enters a place does not enter what was stored there | `means` |
| what is stored hands nothing on to the place | `means` |
| what is exposed is not entered | `means` |
| a frame that calls unknown code hands nothing on | `after_asks` |
| a frame that calls a reader hands nothing on | `after_calls` |
| a function that takes the receiver hands nothing on | `takes_its_own` |
| a wrapper counts as a frame that clears | `not_entered` |
| a frame that calls unknown code need not clear | `after_asks` |
| a frame that calls a known reader need not clear | `after_calls` |
| no frame clears | `receiver_left_over` |
| the untyped `next()` of a generator does not clear | `receiver_left_over` |

A lost position of a tuple, planted in the Rust that closes a declaration that names itself and in what the checker's
types are read into (2027-01-01, each restored after):

| Planted | Seen by |
| --- | --- |
| a tuple loses its last position when its declaration is closed | `recursive_alias_tuples` and `recursive_alias_long_tuples` of both languages, `recursive_alias_each_other`: refused, or the generated Rust does not compile |
| two tuples of different length count as one shape | `a_tuple_with_a_position_more_is_another_type`, added for it; no fixture |
| a tuple of the checker loses its last position | `mapped_call_results`: refused |
