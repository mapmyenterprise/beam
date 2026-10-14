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
