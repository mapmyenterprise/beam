//! Attributes with a fixed meaning that Archi edits in its property sections, on several objects
//! of one type in one undo step (backlog 95, 101; knowledge/archi-internals/diagram-model.md):
//!
//! | key | objects | values | Archi section (`propertysections/`) |
//! |---|---|---|---|
//! | `accessType` | Access relationships | `0` write (default), `1` read, `2` access, `3` read/write | `AccessRelationshipSection` |
//! | `strength` | Influence relationships | any text, `""` default | `InfluenceRelationshipSection` |
//! | `directed` | Association relationships | `true`, `false` (default) | `AssociationRelationshipSection` |
//! | `type` | Junctions | `and` (default, stored as nothing), `or` | `JunctionTypeSection` |
//! | `borderType` | Notes: `0` dog ear (default), `1` rectangle, `2` none; Groups: `0` tabbed (default), `1` rectangle | | `NoteBorderTypeSection`, `GroupBorderTypeSection` |
//!
//! Each section runs one `EObjectFeatureCommand` per selected object in a `CompoundCommand`; a
//! command whose value is already set cannot execute (`canExecute`), so unchanged objects are left
//! out, and nothing to change is [`EditError::Empty`]. EMF writes an attribute only when it differs
//! from its default, so the default value removes the attribute (that is how Archi's file looks).

use super::*;

/// What a key accepts, by the type of the object it is set on.
struct Spec {
    /// Archi's command label (the undo menu text).
    label: &'static str,
    /// The EMF default: stored as "no attribute".
    default: &'static str,
    valid: fn(&str) -> bool,
}

fn spec(key: &str, kind: &str, object: bool) -> Option<Spec> {
    let any = |_: &str| true;
    Some(match (key, kind, object) {
        ("accessType", "AccessRelationship", false) => Spec { label: "Access Type", default: "0", valid: |v| matches!(v, "0" | "1" | "2" | "3") },
        ("strength", "InfluenceRelationship", false) => Spec { label: "Strength", default: "", valid: any },
        ("directed", "AssociationRelationship", false) => Spec { label: "Directed", default: "false", valid: |v| matches!(v, "true" | "false") },
        // IJunction.AND_JUNCTION_TYPE is "" (not written); jArchi and Beam's UI say "and".
        ("type", "Junction", false) => Spec { label: "Junction Type", default: "", valid: |v| matches!(v, "" | "or") },
        ("borderType", "Note", true) => Spec { label: "Border Type", default: "0", valid: |v| matches!(v, "0" | "1" | "2") },
        ("borderType", "Group", true) => Spec { label: "Border Type", default: "0", valid: |v| matches!(v, "0" | "1") },
        _ => return None,
    })
}

impl Editor {
    /// Set `key` to `value` (`None` = the default) on every object in `ids`; see the module
    /// documentation for the keys. One undo step; objects that already have the value are skipped.
    pub(crate) fn cmd_set_attributes(&mut self, ids: &[String], key: &str, value: Option<&str>) -> Result<(), EditError> {
        let at = self.indexed();
        let value = match (key, value) {
            ("type", Some("and")) => "",
            (_, v) => v.unwrap_or(""),
        };
        let mut label = "Set";
        let mut ops = Vec::new();
        for id in ids {
            let (kind, object, common) = if let Some(e) = at.element(id) {
                (e.kind.as_str(), false, &e.common)
            } else if let Some(r) = at.relationship(id) {
                (r.kind.as_str(), false, &r.common)
            } else if let Some((_, o)) = at.object(id) {
                (o.kind.as_str(), true, &o.common)
            } else {
                return Err(EditError::NotFound { id: id.clone() });
            };
            let s = spec(key, kind, object).ok_or_else(|| EditError::UnknownType { kind: format!("{key} on {kind}") })?;
            // A missing value is the default in Archi's sections too (the "Strength" text field empty).
            let v = if value.is_empty() { s.default } else { value };
            if !(s.valid)(v) {
                return Err(EditError::UnknownType { kind: format!("{key}={v}") });
            }
            label = s.label;
            let stored = (v != s.default).then(|| v.to_string());
            let now = common.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            if now != stored {
                ops.push(Op::SetAttr { id: id.clone(), key: key.to_string(), value: stored });
            }
        }
        self.commit(label, ops)
    }
}
