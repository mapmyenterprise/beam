//! Label expressions (Archi's TextRenderer). Rules from the source; the real-Archi oracle is
//! tests/fixtures/expected/labels.txt when present (labels_oracle).

use archimate_core::from_archimate_xml;
use archimate_core::labels::{Index, Renderer};
use archimate_core::view::render_view;

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn render(object_name: &str, expr: &str) -> String {
    let m = from_archimate_xml(BASIC).unwrap();
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    let node = render_view(&m, d).nodes.into_iter().find(|n| n.name == object_name).unwrap();
    let ix = Index::new(&m);
    Renderer::new().render(&ix, ix.obj(&node.id).unwrap(), expr)
}

#[test]
fn basics() {
    assert_eq!(render("Shop App", "${name}"), "Shop App");
    assert_eq!(render("Shop App", "${type}"), "Application Component");
    assert_eq!(render("Shop App", "${property:owner} / ${property:missing}."), "Team A / .");
    assert_eq!(render("Shop App", "${properties}"), "owner: Team A\ncost: 1000");
    assert_eq!(render("Shop App", "${propertiesvalues}"), "Team A\n1000");
    assert_eq!(render("Shop App", "${properties:, :owner}"), "Team A");
    assert_eq!(render("Shop App", "${view{name}"), "${view{name}");
    assert_eq!(render("Shop App", "$view{name} / $model{name}"), "Main View / Fixture Basic");
    assert_eq!(render("Shop App", "$parent{name}"), "App Server");
    assert_eq!(render("Shop App", "$mfolder{name}"), "Application");
    assert_eq!(render("Shop App", "$vfolder{name}"), "Views");
    assert_eq!(render("Shop App", "${viewpoint}"), "None");
}

#[test]
fn conditions_wrap_and_escapes() {
    assert_eq!(render("Shop App", "${if:${property:owner}:has owner}"), "has owner");
    assert_eq!(render("Shop App", "${if:${property:none}:yes:no}"), "no");
    assert_eq!(render("Shop App", "${nvl:${property:none}:fallback}"), "fallback");
    // `\n` in the expression is a line break; `\:` and `\\` are unescaped at the end.
    assert_eq!(render("Shop App", r"a\nb \: \\"), "a\nb : \\");
    assert_eq!(render("Shop App", "${wordwrap:5:aaa bbb ccc}"), "aaa \nbbb \nccc");
}

/// Real Archi's output (tests/build-fixture-labels.ajs): every expression in labels.archimate,
/// rendered by Archi's TextRenderer (`OUT|label|…`), and the model-tree text below folders with an
/// expression (`OUT|tree|…`, the folder's expression rendered on the concept or view).
#[test]
fn labels_oracle() {
    let m = from_archimate_xml(include_str!("../../../tests/fixtures/labels.archimate")).unwrap();
    let ix = Index::new(&m);
    let r = Renderer::new();
    let unescape = |s: &str| {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        }
        out
    };
    let mut failures = Vec::new();
    let mut cases = 0;
    for line in include_str!("../../../tests/fixtures/expected/labels.txt").lines() {
        let f: Vec<&str> = line.splitn(6, '|').collect();
        if f.len() != 6 || f[0] != "OUT" {
            continue;
        }
        cases += 1;
        let (kind, id, class, expr, want) = (f[1], f[2], f[3], unescape(f[4]), unescape(f[5]));
        let Some(obj) = ix.obj(id) else {
            failures.push(format!("{kind} {id} {class}: not found"));
            continue;
        };
        let got = r.render(&ix, obj, &expr);
        if got != want {
            failures.push(format!("{kind} {class} {expr:?}\n   archi {want:?}\n   beam  {got:?}"));
        }
    }
    assert!(cases > 150, "only {cases} oracle lines");
    assert!(failures.is_empty(), "{} of {cases} differ:\n{}", failures.len(), failures.join("\n"));
}
