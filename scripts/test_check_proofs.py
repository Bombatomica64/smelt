#!/usr/bin/env python3
"""Unit tests for check_proofs.py. AnTT itself is not needed: proofs.yml runs it."""

import os
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import check_proofs

INTERVAL = {"name": "a", "op": "add", "left": [0, None], "right": [-1, 2], "result": [-1, None]}
CALLS = {"name": "a", "functions": [[{"call": [1, [1, 0]]}, "closure"], [{"write": 0}]], "ask": 1, "answer": "writes"}
CAPTURES = {"name": "a", "blocks": [[["other"], [1]], [["start", "assign"], []]], "answer": "copied"}
INT32 = {"name": "a", "op": "add", "left": [0, 1], "right": None, "result": None}
NARROWING = {"name": "a", "test": ["&&", ["<", "i", 5], ["!", [">", None, "n"]]], "taken": True, "local": "n",
             "range": [-1, 2]}
COUNTER = {"name": "a", "op": "counter", "left": [0, 1], "up": True, "down": False, "result": [0, 5]}
INTEGERS = {"name": "a", "op": "quotient", "left": [0, 9], "right": [2, 3], "result": [0, 4]}
VIEW = {"name": "a", "records": {"A": None, "B": ["string"]}, "views": [["A", "B"]], "asked": ["A", "B"],
        "answer": "view"}
VIEWS = [VIEW, {**VIEW, "name": "b", "untyped": ["A"], "answer": "kept"}, {**VIEW, "name": "d", "answer": "copy"}]
HELD = {"name": "a", "table": [["Cell", "Link", ["Cell", "Link"]]], "pair": ["Cell", "Link"], "answer": "viewed"}
SEEN = [HELD, {"name": "b", "table": [["Cell", "Link", "apart"]], "pair": ["Cell", "Link"], "answer": "copied"}]
JOINED = {"name": "a", "definitions": [["x", {"both": ["y", {"part": {"text": "a%"}}]}], ["y", None]],
          "asked": "x", "answer": "formatted"}
TEXTS = [JOINED, {"name": "b", "definitions": [["x", {"text": ""}]], "asked": "x", "answer": "printed"}]
MODE = {"name": "a", "unions": {"a.mode": ["fast", "slow"], "b.mode": ["slow"]},
        "definitions": [["a.mode", {"text": "fast"}], ["b.mode", {"tested": ["slow", "off"]}], ["a.mode", "b.mode"], ["a.mode", None]],
        "views": [["a", "b"]], "asked": "b.mode", "answer": "text"}
MODES = [MODE, {**MODE, "name": "b", "answer": "variants"}]
NEST = {"name": "a", "params": ["Nest", "Held"], "edges": [["Nest", "grows", "Nest"], ["Nest", "gives", "Held"]],
        "endless": ["Nest"]}
RECEIVER = {"name": "a", "facts": [["exposed", "relay"], ["calls", "relay", "reader"], ["takes", "reader"]], "clears": ["relay"]}
COMPARED = {"name": "a", "classes": {"A": [], "B": ["A"]}, "says": {"A": "relatives"}, "by_value": ["B"], "pair": ["A", "B"],
            "answer": "asks"}
ITSELF = {key: value for key, value in COMPARED.items() if key != "pair"} | {"slot": "A"}
OBJECTS = [COMPARED, {**COMPARED, "name": "b", "answer": "never"}, {**COMPARED, "name": "c", "answer": "object"},
           {**ITSELF, "name": "d", "answer": "differs"}, {**ITSELF, "name": "e", "answer": "itself"}]
CAST = {"name": "a", "types": {"any": "erased", "rows": {"list": "n"}, "Row": {"record": ["rows"]}}, "casts": [["any", "Row"]],
        "ask": "n", "answer": "linked"}
COUNTED = {"name": "counter", "starts": [0, 1], "steps": [{"adds": [-1, 1], "clocks": [[0, 3]]}], "result": None}
CASTS = [CAST, {**CAST, "name": "b", "answer": "copied"}]
TABLES = [{"name": "asked", "uses": ["asks", "other_written"], "answer": "match"},
          {"name": "written", "uses": ["asks", "writes"], "answer": "container"}]

RELATION = {"name": "a", "pairs": {"A-B": ["all", True, "A-B"], "C-D": ["any", "A-B", False]},
            "asks": [["C-D", "relates"], ["A-B", "relates"]]}
RELATIONS = [RELATION, {"name": "b", "pairs": {"A-B": False}, "asks": [["A-B", "refused"]]}]
GENERIC = {"name": "a", "does": {"f": ["read", ["g"]], "g": ["keep"]}, "ask": "f", "answer": "erased"}
GENERICS = [GENERIC, {**GENERIC, "name": "b", "answer": "generic"}]
TYPE_TEST = {"name": "a", "of": "number", "test": {"member": ["it", "then"]}, "answer": False}
REQUEST = {"name": "a", "asks": ["number", ["tuple", ["list", "number"], "text"]], "taken": 1}
REQUESTS = [REQUEST]
TYPE_TESTS = [TYPE_TEST, {**TYPE_TEST, "name": "b", "of": "promise", "answer": True},
              {**TYPE_TEST, "name": "c", "of": "object", "answer": None}]
HELD_FUNCTION = {"name": "a", "facts": [["store", "say", "plain"], ["getter", "say", "make"], ["returns", "make", "counts"]],
                 "counting": ["counts"], "ask": {"answer": {"slot": "say"}}, "answer": "whole"}
CALLED = [HELD_FUNCTION, {**HELD_FUNCTION, "name": "b", "answer": "typed"}]
INSTALL = {"name": "a", "functions": {"f": [], "g": ["f"]}, "run": ["g", "assign"], "ask": "f", "answer": "checked"}
INSTALLED = [INSTALL, {**INSTALL, "name": "b", "answer": "direct"}]
OPEN = {"name": "a", "open": True, "whole": False, "removes": False, "wide": False, "answer": "checked"}
OPENED = [OPEN, OPEN | {"name": "b", "whole": True, "answer": "direct"}]
CALLBACK = {"name": "a", "body": [["makes", "t"], ["moves", "f", "t"], ["walks", "f"]], "asked": "f", "answer": "position"}
CALLBACKS = [CALLBACK, {**CALLBACK, "name": "b", "answer": "any"}]
TESTED = {"name": "a", "absent": "null", "test": "instance", "outcome": True, "answer": "present"}
PRESENCE = [TESTED, {**TESTED, "name": "b", "outcome": False, "answer": "unproved"}]
KEYED = {"name": "a", "members": ["R", "P", "T"], "plain": ["P"], "uses": [["R", "P"], ["P", "T"]],
         "unchecked": ["R"], "deleted": False, "lacked": ["R", "T"]}
KEYS = [KEYED]

HANDLE = {"name": "a", "places": {"p": "number", "w": "unknown"}, "gets": [["p", "new"], ["w", "p", "closure"], ["p", "erased"]],
          "ask": "p", "answer": "accessor"}
WRITTEN = {"name": "c", "places": {"p": "number", "q": "unknown"}, "gets": [["p", "new"], ["q", "p"]], "writes": ["q"],
           "answer": "beside"}
HANDLES = [HANDLE, {**HANDLE, "name": "b", "answer": "record"}, WRITTEN, {**WRITTEN, "name": "d", "answer": "field"}]
TUPLE = {"name": "a", "places": {"p": ["tuple", "number", "string"], "ps": ["list", ["tuple", "number", "string"]], "a": "any"},
         "flows": [["p", "ps[0]"], ["ps", "a"]], "writes": ["a[0]"], "ask": "p", "answer": "shared"}
TUPLES = [TUPLE, {**TUPLE, "name": "b", "answer": "value"}]


def cycle(**changes):
    """A valid cycle case, with `changes`."""
    return {"name": "a", "components": [["leaf"], ["node"]], "edges": [["node", "leaf", "late"]],
            "type": "node", "answer": "plain", **changes}


CYCLES = [cycle(name=f"case_{answer}", answer=answer) for answer in check_proofs.COLLECTIONS]


def default(**changes):
    """A valid default case, with `changes`."""
    return {"name": "a", "finished": ["leaf", "node"], "fields": [["node", ["leaf", "node"]]],
            "field": ["node", ["leaf", "node"]], "answer": "option", **changes}


DEFAULTS = [default(name=f"case_{answer}", answer=answer) for answer in check_proofs.STORAGES]


def zone(**changes):
    """A valid zone case, with `changes`."""
    return {"name": "a", "facts": [["i", "len", -1]], "query": ["i", "len", -1], "answer": "proved", **changes}


def zones(*first):
    """Zone cases that expect every answer, `first` ahead of the others."""
    return [*first, *(zone(name=f"case_{answer}", answer=answer) for answer in check_proofs.ANSWERS)]


def loan(**changes):
    """A valid loan case, with `changes`."""
    return {"name": "a", "ends": [0], "points": [[["read"], [1]], [["use"], []]], "answer": "place", **changes}


LOANS = [loan(name=f"case_{answer}", answer=answer) for answer in check_proofs.LOAN_ANSWERS]


NAMES = [{"name": "a", "records": {"A": {"f": "B"}, "B": {}}, "meets": [["A", "B"]], "untyped": ["A"],
          "marked": ["A", "B"]}]


def shared(**changes):
    """A valid sharing case, with `changes`."""
    return {"name": "a", "functions": [{"owns": ["x"], "blocks": [[[["fresh", "x"], ["site", "s", "y", "x"], ["look", "y"]],
                                                                   []]]}], "copies": [], "answer": "valid", **changes}


SHARED = [shared(name=f"case_{answer}", answer=answer) for answer in check_proofs.sharing_cases.ANSWERS]


KEY_ORDER = {"name": "a", "parts": [["b?", "1"], "c", "..."], "order": None}
KEY_ORDERS = [KEY_ORDER, {"name": "b", "parts": ["b", ["c?"]], "order": ["b", "c?"]}]


def rendered(**changes):
    """The module `Cases` from valid cases of every file, but for the files in `changes`."""
    valid = {"zones": zones(), "intervals": [INTERVAL], "calls": [CALLS], "captures": [CAPTURES], "int32": [INT32],
             "integers": [INTEGERS], "cycles": CYCLES, "defaults": DEFAULTS, "views": VIEWS, "handles": HANDLES,
             "tuples": TUPLES, "keys": KEYS, "seen": SEEN, "plain": TEXTS, "generics": GENERICS,
             "type_tests": TYPE_TESTS, "requests": REQUESTS, "called": CALLED,
             "installed": INSTALLED, "open": OPENED, "turns": CALLBACKS, "presence": PRESENCE,
             "loans": LOANS, "names": NAMES, "sharing": SHARED, "variants": MODES, "endless": [NEST], "receiver": [RECEIVER],
             "objects": OBJECTS, "crossed": CASTS, "counted": [COUNTED],
             "constants": TABLES, "relations": RELATIONS, "key_orders": KEY_ORDERS}
    cases = {**valid, **changes}
    return check_proofs.render(*(cases.pop(name) for name in check_proofs.CASE_FILES), *cases)


class Render(unittest.TestCase):
    """The shared cases as AnTT text."""

    def test_the_committed_cases_render(self):
        check_proofs.render(*(check_proofs.load_cases(name) for name in check_proofs.CASE_FILES))

    def test_a_case_keeps_its_facts_steps_and_answer(self):
        case = zone(then=[{"assign": ["i", "i", 1]}, {"forget": "j"}, {"guard": [["i", 2], ">=", 5, False]}])
        self.assertEqual(
            check_proofs.render_zone(case),
            "answer 4 [ ([ assume (fact 1 2 (neg_of_nat 1)) ] ++ [ assign 1 1 (of_nat 1) ] ++ [ havoc 3 ] "
            "++ given (guard ge (1, of_nat 2) (0, of_nat 5) false)) ] 1 2 (neg_of_nat 1) ≡ proved")

    def test_a_key_order_says_which_keys_may_be_absent_and_which_are_numbers(self):
        self.assertEqual(
            [check_proofs.render_key_order(case) for case in KEY_ORDERS],
            ["KeyOrder.walk (λ k. Captures.member k [ 1 ]) [ KeyOrder.key 0 true, KeyOrder.key 1 false, "
             "KeyOrder.key 2 false, KeyOrder.unknown ] [] ≡ none",
             "KeyOrder.walk (λ k. Captures.member k []) [ KeyOrder.key 0 false, KeyOrder.key 1 true ] [] "
             "≡ some [ (0, false), (1, true) ]"])

    def test_key_orders_need_an_order_and_none(self):
        for case in KEY_ORDERS:
            with self.assertRaises(check_proofs.CaseError):
                rendered(key_orders=[case])

    def test_zero_is_variable_0(self):
        self.assertIn("fact 0 1 (of_nat 0)", check_proofs.render_zone(zone(facts=[["zero", "i", 0]])))

    def test_an_open_end_is_no_bound(self):
        self.assertTrue(check_proofs.render_interval(INTERVAL).startswith("add (interval (some (of_nat 0)) none)"))

    def test_an_int32_operation_or_test_keeps_its_operands(self):
        self.assertEqual(check_proofs.render_int32(INT32),
                         "Int32.add (some (Int32.range (of_nat 0) (of_nat 1))) none ≡ none")
        self.assertEqual(
            check_proofs.render_int32(NARROWING),
            "Int32.refine (λ n. Int32.int32) (Int32.conjunction "
            "(Int32.compare lt (Int32.local 0) (Int32.value 1 (some (Int32.range (of_nat 5) (of_nat 5))))) "
            "(Int32.negation (Int32.compare gt (Int32.value 2 none) (Int32.local 1)))) true (λ n. Int32.int32) 1 "
            "≡ Int32.range (neg_of_nat 1) (of_nat 2)")
        before = "(λ n. cond (Bool.eqb n 0) (Int32.range (of_nat 0) (of_nat 9)) (Int32.int32))"
        self.assertEqual(
            check_proofs.render_int32({"name": "a", "before": {"i": [0, 9]}, "test": "opaque", "taken": False,
                                       "local": "i", "range": [0, 9]}),
            f"Int32.refine {before} Int32.opaque false {before} 0 ≡ Int32.range (of_nat 0) (of_nat 9)")
        self.assertEqual(check_proofs.render_int32(COUNTER),
                         "Int32.counter (Int32.range (of_nat 0) (of_nat 1)) true false "
                         "≡ Int32.range (of_nat 0) (of_nat 5)")

    def test_an_int32_case_outside_the_format_is_refused(self):
        for case in (INT32 | {"op": "xor"}, INT32 | {"shift": 1}, INT32 | {"left": [0, None]},
                     {"name": "a", "op": "shr", "left": None, "shift": 1, "result": None},
                     NARROWING | {"taken": 1}, NARROWING | {"test": ["!", True, True]},
                     NARROWING | {"test": ["<", "i"]}, NARROWING | {"test": ["~", True]},
                     NARROWING | {"before": {"i": None}}, COUNTER | {"up": 1}, COUNTER | {"left": None}):
            with self.subTest(case), self.assertRaises(check_proofs.CaseError):
                rendered(int32=[case])

    def test_an_integer_operation_keeps_its_operands(self):
        self.assertEqual(check_proofs.render_integers(INTEGERS),
                         "Integers.quotient (Int32.range (of_nat 0) (of_nat 9)) (Int32.range (of_nat 2) (of_nat 3)) "
                         "≡ some (Int32.range (of_nat 0) (of_nat 4))")

    def test_an_integer_case_outside_the_format_is_refused(self):
        for case in (INTEGERS | {"op": "divide"}, INTEGERS | {"shift": 1}, INTEGERS | {"left": None},
                     INTEGERS | {"op": "imul", "result": None}, INTEGERS | {"op": "or", "bits": -1},
                     {"name": "a", "op": "shifted_left", "left": [0, 1], "shift": None, "result": [0, 1]}):
            with self.subTest(case), self.assertRaises(check_proofs.CaseError):
                rendered(integers=[case])

    def test_a_view_case_numbers_its_records(self):
        self.assertEqual(
            check_proofs.render_view(VIEWS[1]),
            "judge [ (0, 1) ] [ none, some (members true false false) ] [ 0 ] 0 1 ≡ kept")

    def test_a_key_case_asks_the_members_that_admit_undefined(self):
        self.assertEqual(
            check_proofs.render_keys(KEYED),
            "[ lacked 3 [ (0, 1), (1, 2) ] [ 0 ] false 0, lacked 3 [ (0, 1), (1, 2) ] [ 0 ] false 2 ] ≡ [ true, true ]")

    def test_a_key_case_outside_the_format_is_refused(self):
        for change in ({"use": []}, {"lacked": ["P"]}, {"lacked": ["Q"]}, {"uses": [["R", "Q"]]}, {"unchecked": ["Q"]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(keys=[{**KEYED, **change}])

    def test_a_view_case_outside_the_format_is_refused(self):
        for change in ({"record": {}}, {"answer": "maybe"}, {"asked": ["B", "A"]}, {"untyped": ["C"]},
                       {"records": {"A": [], "B": ["string"]}}, {"records": {"A": None, "B": ["date"]}}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(views=[*VIEWS, {**VIEW, "name": "c", **change}])
        with self.assertRaises(check_proofs.CaseError):
            rendered(views=[VIEW])

    def test_a_handle_case_numbers_its_places_and_types(self):
        self.assertEqual(
            check_proofs.render_handle(HANDLE),
            "Handles.read 2 (λ k. get_or [ 1, 0 ] k 0) [ (0, Handles.made), (1, Handles.copy 0), (0, Handles.other) ] "
            "0 ≡ Handles.accessor")

    def test_a_handle_case_names_the_places_that_are_written(self):
        self.assertEqual(
            check_proofs.render_handle(WRITTEN),
            "Handles.beside 2 (λ k. get_or [ 1, 0 ] k 0) [ (0, Handles.made), (1, Handles.copy 0) ] [ 1 ] [ 0, 1 ] ≡ true")
        for change in ({"answer": "record"}, {"writes": ["x"]}, {"ask": "p"}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, KeyError)):
                check_proofs.render_handle({**WRITTEN, **change})

    def test_a_handle_case_outside_the_format_is_refused(self):
        for change in ({"place": {}}, {"answer": "maybe"}, {"ask": "x"}, {"gets": [["p", "x"]]}, {"gets": [["x", "new"]]},
                       {"gets": [["p", "new", "twice"]]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(handles=[*HANDLES, {**HANDLE, "name": "c", **change}])
        with self.assertRaises(check_proofs.CaseError):
            rendered(handles=[HANDLE])

    def test_a_seen_case_numbers_its_records(self):
        self.assertEqual(
            check_proofs.render_seen(HELD),
            "Seen.plan 1 [ (((0, 1), Seen.nested 0 1)) ] 0 1 ≡ Seen.viewed",
        )
        for change in ({"answer": "maybe"}, {"table": [["Cell", "Link", ["Cell"]]]}, {"pair": ["Cell"]}, {"depth": 1}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, ValueError)):
                check_proofs.render_seen({**HELD, **change})
        with self.assertRaises(check_proofs.CaseError):
            rendered(seen=[HELD])

    def test_a_request_case_keeps_the_order_of_the_parts(self):
        end = "Requests.end"
        number = f"(Requests.part 0 {end} {end})"
        text = f"(Requests.part 1 {end} {end})"
        pair = f"(Requests.part 4 (Requests.part 2 {number} {text}) {end})"
        self.assertEqual(check_proofs.render_request(REQUEST), f"Requests.taken 6 [] [ {number}, {pair} ] ≡ 1")
        for change in ({"asks": [["list"]]}, {"asks": ["map"]}, {"taken": 3}, {"taken": True}, {"depth": 1}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render_request({**REQUEST, **change})

    def test_a_generic_case_numbers_its_functions(self):
        plan = "2 [ (0, Generics.read), (0, Generics.pass 1), (1, Generics.keep) ] 0 ≡ Generics.erased"
        # A list, which is linked where it is kept, unless the case says otherwise.
        for container, linked in (({}, "true"), ({"container": "list"}, "true"), ({"container": "set"}, "false")):
            with self.subTest(container):
                self.assertEqual(
                    check_proofs.render_generic({**GENERIC, **container}), f"Generics.plan {linked} {plan}")

    def test_a_type_test_case_outside_the_format_is_refused(self):
        for change in ({"test": {"most": "it"}}, {"test": {"member": ["it", "size"]}}, {"of": "date"}, {"extra": 1}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(type_tests=[*TYPE_TESTS, {**TYPE_TEST, "name": "d", **change}])
        with self.assertRaises(check_proofs.CaseError):
            rendered(type_tests=[TYPE_TEST])

    def test_a_generic_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"ask": "h"}, {"does": {"f": ["write"]}}, {"does": {"f": [["h"]]}},
                       {"does": {"f": [["f", "f"]]}}, {"depth": 1}, {"container": "map"}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render_generic({**GENERIC, **change})
        with self.assertRaises(check_proofs.CaseError):
            rendered(generics=[GENERIC])

    def test_an_open_case_outside_the_format_is_refused(self):
        self.assertEqual(check_proofs.render_open(OPEN), "Open.plan (Open.opens true false false) false ≡ Open.checked")
        for change in ({"open": 1}, {"whole": 0}, {"removes": "no"}, {"wide": None}, {"answer": "maybe"}, {"steps": []}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render_open(OPEN | change)
        with self.assertRaises(check_proofs.CaseError):
            rendered(open=[OPEN])

    def test_a_called_case_numbers_its_slots_and_functions(self):
        self.assertEqual(
            check_proofs.render_called(HELD_FUNCTION),
            "only [ Called.store 0 0, Called.getter 0 1, Called.returns 1 2 ] (Called.answer (Called.slot 0)) "
            "(outside [ 2 ]) ≡ false")
        self.assertIn("(Called.body 1) (outside []) ≡ true", check_proofs.render_called(
            {**HELD_FUNCTION, "counting": [], "ask": {"body": "make"}, "answer": "typed"}))

    def test_a_called_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"ask": {"slot": "tell"}}, {"ask": {"name": "say"}}, {"facts": [["store", "say"]]},
                       {"facts": [["write", "say"]]}, {"rounds": 1}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(called=[*CALLED, {**HELD_FUNCTION, "name": "c", **change}])
        with self.assertRaises(check_proofs.CaseError):
            rendered(called=[HELD_FUNCTION])

    def test_an_installed_case_numbers_its_functions(self):
        self.assertEqual(
            check_proofs.render_installed(INSTALL),
            "Installed.decide 2 [ [], [ 0 ] ] [ Installed.refers 1, Installed.fills ] 0 ≡ Installed.checked")

    def test_an_installed_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"ask": "h"}, {"run": ["h"]}, {"functions": {"f": ["h"]}}, {"rounds": 1}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, KeyError)):
                rendered(installed=[*INSTALLED, {**INSTALL, "name": "c", **change}])
        with self.assertRaises(check_proofs.CaseError):
            rendered(installed=[INSTALL])

    def test_a_presence_case_negates_its_test(self):
        self.assertEqual(
            check_proofs.render_presence({**TESTED, "test": ["not", "is_null"]}),
            "Presence.proves (Presence.only Presence.null) (Presence.negated (Presence.equals true Presence.null)) true ≡ true")

    def test_a_presence_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"absent": "none"}, {"test": "map"}, {"test": ["and", "truth"]}, {"outcome": 1}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, KeyError)):
                check_proofs.render_presence({**TESTED, **change})

    def test_a_counted_case_names_the_clocks_around_each_step(self):
        self.assertEqual(
            check_proofs.render_counted(COUNTED),
            "Counted.stretched (Int32.range (of_nat 0) (of_nat 1)) (Counted.site (neg_of_nat 1) (of_nat 1) "
            "(Counted.runs_of ((Int32.range (of_nat 0) (of_nat 3)) ∷ [])) ∷ []) ≡ none")
        with self.assertRaises(check_proofs.CaseError):
            check_proofs.render_counted({**COUNTED, "loops": 1})

    def test_a_constant_case_outside_the_format_is_refused(self):
        for change in ({"uses": ["reads"]}, {"answer": "maybe"}, {"table": "T"}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, KeyError)):
                check_proofs.render_constant({**TABLES[0], **change})

    def test_a_relation_case_numbers_its_pairs(self):
        self.assertEqual(
            check_proofs.render_relation(RELATION),
            "Relate.answers [ (Relate.both Relate.yes (Relate.ask 0)), (Relate.either (Relate.ask 0) Relate.no) ] 3 "
            "[] [] [ 1, 0 ] ≡ [ true, true ]")

    def test_a_relation_case_outside_the_format_is_refused(self):
        for change in ({"asks": [["A-B", "maybe"]]}, {"asks": [["E-F", "relates"]]}, {"pairs": {"A-B": ["both", True, True]}},
                       {"pairs": {"A-B": "E-F"}}, {"answer": "relates"}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, KeyError)):
                check_proofs.render_relation({**RELATION, **change})

    def test_a_turns_case_numbers_its_locals(self):
        self.assertEqual(
            check_proofs.render_turns(CALLBACK),
            "Turns.argument 2 [ Turns.makes 0, Turns.moves 1 0, Turns.walks 1 ] 1 ≡ Turns.position")

    def test_a_turns_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"body": [["waits", "f"]]}, {"body": [["makes", "f", "g"]]},
                       {"body": [["moves", "f"]]}, {"asked": "x"}, {"rounds": 1}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(turns=[*CALLBACKS, {**CALLBACK, "name": "c", **change}])
        for cases in ([CALLBACK], CALLBACKS[1:], []):
            with self.subTest(cases), self.assertRaises(check_proofs.CaseError):
                rendered(turns=cases)

    def test_valid_cases_of_every_file_render(self):
        self.assertIn("turns_a", rendered())

    def test_a_tuple_case_lists_its_flows_at_each_level(self):
        rows, one = "place 2 (short 4 [] false)", "place 2 (short 4 [ any ] false)"
        inner = "place 1 (short 4 [ any ] false)"
        self.assertEqual(
            check_proofs.render_tuple(TUPLE),
            f"Tuples.judge 6 4 [ (place 0 (short 4 [] false), {inner}), (tuple 0, tuple 0), (tuple 0, {inner}), "
            f"(place 1 (short 4 [] false), {rows}), (tuple 0, {one}) ] [ {one} ] 0 ≡ Tuples.shared")

    def test_a_tuple_case_outside_the_format_is_refused(self):
        for change in ({"place": {}}, {"answer": "maybe"}, {"ask": "a"}, {"ask": "x"}, {"flows": [["p", "x"]]}, {"writes": ["p[2]"]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(tuples=[*TUPLES, {**TUPLE, "name": "c", **change}])
        with self.assertRaises(check_proofs.CaseError):
            rendered(tuples=[TUPLE])

    def test_a_variants_case_numbers_its_variables_and_texts(self):
        self.assertEqual(
            check_proofs.render_variants(MODE),
            "Variants.grouped 4 (Variants.spelled [ 0, 0 ]) (λ a. false) (λ a. false) "
            "[ (0, (Variants.text 0)), (1, (Variants.tested [ 1, 2 ])), (0, (Variants.read 1)), (0, Variants.other) ] "
            "[ (0, 1) ] 1 [ 1 ] ≡ Variants.stays_text",
        )
        with self.assertRaises(check_proofs.CaseError):
            check_proofs.render_variants({**MODE, "definitions": [["a.mode", {"texts": "fast"}]]})
        with self.assertRaises(check_proofs.CaseError):
            rendered(variants=[MODE])

    def test_a_receiver_case_lists_every_frame_last_first(self):
        self.assertEqual(
            check_proofs.render_receiver(RECEIVER),
            "Receiver.clearing 2 [ Receiver.exposed 0, Receiver.calls 0 1, Receiver.takes 1 ] ≡ some [ false, true ]")
        for change in ({"clears": ["other"]}, {"facts": [["calls", "relay"]]}, {"facts": [["reads", "relay"]]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(receiver=[{**RECEIVER, **change}])

    def test_an_objects_case_gives_the_orders_of_python(self):
        table = ("(λ c. get_or [ [ 0 ], [ 1 ], [ 2 ], [ 3 ], [ 4 ], [ 5 ], [ 6 ], [ 7, 6 ] ] c []) (λ c. get_or [ "
                 "some (Objects.value 0), some (Objects.value 1), some (Objects.value 2), some (Objects.value 3), "
                 "some (Objects.value 2), some (Objects.value 1), some Objects.relatives, none ] c none) "
                 "(λ c. get_or [ false, false, false, false, false, false, true, false ] c false) [ 0, 1, 2, 3, 4, 5, 6, 7 ]")
        self.assertEqual(check_proofs.render_objects(COMPARED), f"Objects.decide {table} 6 7 ≡ Objects.asks")
        self.assertEqual(check_proofs.render_objects({**ITSELF, "answer": "differs"}), f"Objects.may_differ {table} 6 ≡ true")
        for change in ({"answer": "itself"}, {"says": {"A": "other"}}, {"by_value": ["C"]}, {"pair": ["A", "C"]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render_objects({**COMPARED, **change})
        with self.assertRaises(check_proofs.CaseError):
            rendered(objects=OBJECTS[:-1])

    def test_a_crossed_case_numbers_its_types(self):
        self.assertEqual(
            check_proofs.render_crossed(CAST),
            "Crossed.plan 4 (λ t. get_or [ Crossed.erased, Crossed.array 3, Crossed.made [ 1 ], Crossed.made [] ] t "
            "(Crossed.made [])) [ (0, 2) ] 3 ≡ Crossed.linked")
        for change in ({"answer": "moved"}, {"types": {"any": {"tuple": ["n"]}}}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                check_proofs.render_crossed({**CAST, **change})
        with self.assertRaises(check_proofs.CaseError):
            rendered(crossed=[CAST])

    def test_a_plain_case_numbers_its_variables(self):
        self.assertEqual(
            check_proofs.render_plain(JOINED),
            "Plain.plan 2 [ (0, (Plain.both (Plain.name 1) (Plain.part (Plain.text [ 97, 37 ])))), "
            "(1, Plain.opaque) ] 0 ≡ Plain.formatted",
        )
        for change in ({"answer": "maybe"}, {"definitions": [["x", {"slice": "x"}]]}, {"rounds": 1},
                       {"definitions": [["x", {"both": ["x"]}]]}, {"definitions": [["x", {"text": "a", "part": "x"}]]}):
            with self.subTest(change), self.assertRaises((check_proofs.CaseError, ValueError)):
                check_proofs.render_plain({**JOINED, **change})
        with self.assertRaises(check_proofs.CaseError):
            rendered(plain=[JOINED])

    def test_a_case_outside_the_format_is_refused(self):
        for change in ({"fact": []}, {"answer": "maybe"}, {"query": ["i", "len", 0.5]}, {"query": ["i", "len", True]},
                       {"then": [{"assign": ["i", "i"]}]}, {"then": [{"guard": ["i", "<", "len", 1]}]},
                       {"then": [{"wait": "i"}]}, {"name": "A b"}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(zones=zones(zone(**change)))

    def test_a_cycle_case_numbers_types_and_components_in_order(self):
        self.assertEqual(check_proofs.render_cycle(cycle()),
                         "collection [ link 1 0 true ] [ 0, 1 ] 1 ≡ plain")

    def test_a_cycle_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"edges": [["node", "other", "late"]]}, {"type": "other"},
                       {"edges": [["node", "leaf", "later"]]}, {"components": [["node"], ["node"]]}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(cycles=[*CYCLES, cycle(**change)])
        with self.assertRaises(check_proofs.CaseError):
            rendered(cycles=CYCLES[:1])

    def test_a_default_case_names_records_by_when_they_finish(self):
        self.assertEqual(check_proofs.render_default(default()), "storage (field 1 [ 0, 1 ]) ≡ Default.option")

    def test_a_default_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"field": ["node", ["leaf"]]}, {"finished": ["node"]},
                       {"finished": ["leaf", "node", "node"]}, {"fields": []}, {"walk": 1}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(defaults=[*DEFAULTS, default(**change)])
        with self.assertRaises(check_proofs.CaseError):
            rendered(defaults=DEFAULTS[:1])

    def test_a_call_passes_position_0_on(self):
        self.assertEqual(
            check_proofs.render_calls(CALLS),
            "may_write 7 [ [ call 1 [ 0, 2, 1 ], write 0 ], [ write 1 ] ] 0 2 ≡ writes")
        self.assertIn("] 0 0 ≡", check_proofs.render_calls({**CALLS, "ask": "closure"}))

    def test_a_calls_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"functions": [[{"call": [2, [1, 0]]}]]},
                       {"functions": [[{"call": [0, [1]]}]]}, {"functions": [[{"wait": 1}]]}, {"lists": 2}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(calls=[{**CALLS, **change}])

    def test_a_sharing_case_brings_its_notes(self):
        checked, proof = check_proofs.sharing_cases.render(shared())
        self.assertEqual(proof, "refl")
        self.assertIn("[ ([ Sharing.fresh 1001 0, Sharing.site 0 1 0 [], Sharing.look 1 [] ], []) ]", checked)
        self.assertIn("(Settled.notes [ [ [] ] ] [ [ [] ] ]) ≡ true", checked)

    def test_a_sharing_case_outside_the_format_is_refused(self):
        for functions in ([{"owns": [], "blocks": [[[["read", "x"]], []]]}], [{"owns": [], "blocks": [[[], [1]]]}]):
            with self.assertRaises(check_proofs.CaseError):
                rendered(sharing=[shared(functions=functions)])

    def test_a_sharing_case_cuts_its_notes(self):
        blocks = [[[["fresh", "x"], ["site", "s", "y", "x.0.1.2.3"]], [1]], [[["look", "y"]], []]]
        checked, _ = check_proofs.sharing_cases.render(shared(functions=[{"owns": ["x"], "blocks": blocks}]))
        cell = "(Sharing.inside 2 (Sharing.inside 1 (Sharing.inside 0 (Sharing.slot 0))))"
        self.assertIn(f"record {{ name = 1; deep = true; cell = {cell} }}", checked)

    def test_a_loan_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"ends": [-1]}, {"points": [[["take"], []]]}, {"points": [[["use"], [1]]]},
                       {"ask": 0}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(loans=[{**LOANS[0], **change}])

    def test_a_names_case_outside_the_format_is_refused(self):
        for change in ({"marked": ["C"]}, {"ask": 0}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(names=[{**NAMES[0], **change}])

    def test_a_captures_case_starts_at_block_0(self):
        self.assertEqual(
            check_proofs.render_captures(CAPTURES),
            "capture 3 [ ([ other ], [ 1 ]), ([ start, Captures.assign ], []) ] [ other ] [ 1 ] ≡ copied")

    def test_a_captures_case_outside_the_format_is_refused(self):
        for change in ({"answer": "maybe"}, {"blocks": [[["wait"], []]]}, {"blocks": [[[], [1]]]},
                       {"blocks": [[[]]]}, {"ask": 0}):
            with self.subTest(change), self.assertRaises(check_proofs.CaseError):
                rendered(captures=[{**CAPTURES, **change}])

    def test_a_repeated_name_or_a_missing_kind_of_answer_is_refused(self):
        with self.assertRaises(check_proofs.CaseError):
            rendered(zones=zones(zone(), zone()))
        with self.assertRaises(check_proofs.CaseError):
            rendered(zones=[zone()])
        with self.assertRaises(check_proofs.CaseError):
            rendered(intervals=[])
        with self.assertRaises(check_proofs.CaseError):
            rendered(calls=[])
        with self.assertRaises(check_proofs.CaseError):
            rendered(int32=[])
        with self.assertRaises(check_proofs.CaseError):
            rendered(integers=[])
        with self.assertRaises(check_proofs.CaseError):
            rendered(captures=[])


class Verdict(unittest.TestCase):
    """What the gate makes of AnTT's report."""

    def test_only_a_clean_acceptance_of_every_file_passes(self):
        modules = [{"name": "smelt"}, {"name": "smelt.A"}]
        self.assertEqual(
            check_proofs.report_problems({"verdict": "accepted", "modules": modules}, {"smelt", "smelt.A"}), [])
        for verdict in ("accepted:with-axioms", "accepted:with-holes", "rejected:user"):
            self.assertEqual(len(check_proofs.report_problems({"verdict": verdict, "modules": modules}, {"smelt"})), 1)
        self.assertEqual(
            len(check_proofs.report_problems({"verdict": "accepted", "modules": modules}, {"smelt.B"})), 1)

    def test_the_root_module_is_the_library(self):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("Lib.antt", "A.antt", "A/B.antt"):
                path = pathlib.Path(folder) / name
                path.parent.mkdir(exist_ok=True)
                path.touch()
            self.assertEqual(check_proofs.module_names(pathlib.Path(folder)), {"smelt", "smelt.A", "smelt.A.B"})


if __name__ == "__main__":
    unittest.main()
