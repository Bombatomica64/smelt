//! Which records are converted from an erased object that may contain itself
//! (`crate::self_holding`), and which keep the storage they had.

use super::source_for;

/// A record that reaches its own type is one handle per erased object, whatever
/// lies between: an optional, a list, a map, a union, another record.
#[test]
fn a_record_that_holds_itself_is_opened_before_its_fields() {
    for fields in [
        "next?: Node_",
        "next: Node_[]",
        "next: Record<string, Node_>",
        "next: Node_ | string",
        "next: [Node_, number]",
        "next: Other",
    ] {
        let source = source_for(&format!(
            "interface Node_ {{ id: number; {fields} }}\ninterface Other {{ back: Node_ }}\nfunction read(value: any): Node_ {{ return value as Node_; }}\nconst raw: any = {{ id: 1 }}; raw.next = raw;\nconsole.log(read(raw).id);\n"
        ));
        assert!(
            source.contains("SmeltOpenRecord::<Node_>::open"),
            "{fields}: {source}"
        );
        assert!(
            source.contains("struct Node_(::std::rc::Rc<"),
            "{fields}: {source}"
        );
    }
}

/// A record that cannot contain itself is converted as it always was.
#[test]
fn a_record_that_holds_no_other_of_its_type_is_not_opened() {
    let source = source_for(
        "interface Leaf { id: number }\ninterface Pair { left: Leaf; right: Leaf }\nfunction read(value: any): Pair { return value as Pair; }\nconst raw: any = { left: { id: 1 }, right: { id: 2 } };\nconsole.log(read(raw).left.id);\n",
    );
    assert!(!source.contains("SmeltOpenRecord"), "{source}");
}

/// Text holds no object twice, so a decoded tree keeps its by-value storage.
#[test]
fn a_decoded_tree_stays_by_value() {
    let source = source_for(
        "interface Tree { id: number; kids: Tree[] }\nconst tree: Tree = JSON.parse('{\"id\":1,\"kids\":[]}');\nconsole.log(tree.kids.length);\n",
    );
    assert!(!source.contains("SmeltOpenRecord"), "{source}");
    assert!(source.contains("struct Tree {"), "{source}");
}
