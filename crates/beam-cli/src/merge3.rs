//! `beam merge3`: the three-way merge (story 60) of three files, made to be Git's merge driver.
//!
//! Git gives three files and takes the result from the second one. It asks for exit code 0 if all is well
//! and another below 129 for a conflict; 1 and 2 are both that. In either case the user is left with a
//! file that opens: after 1 the merged one, after 2 his own, untouched.

use std::io::Write;
use std::path::Path;

use archimate_core::compare::{compare, summary};
use archimate_core::merge3::{merge, MergeChoice, MergeConflict, MergeDecisions, MergeValue};
use archimate_core::text::{self, word};
use archimate_core::{Common, Model};
use serde_json::json;

use crate::commands::{say, to_json};
use crate::files::{self, ModelFile};
use crate::{Answer, Done};

/// Characters of a value and names of objects in the readable list.
const SHOWN: usize = 80;
const NAMED: usize = 5;

fn decisions(args: &crate::Merge3) -> Result<MergeDecisions, String> {
    let all = match (args.all_ours, args.all_theirs) {
        (true, _) => Some(MergeChoice::Ours),
        (_, true) => Some(MergeChoice::Theirs),
        _ => None,
    };
    let mut decisions = MergeDecisions { all, ..Default::default() };
    for decision in &args.choose {
        // Ids hold what they like, also `=`: the last one counts.
        let Some((what, side)) = decision.rsplit_once('=') else {
            return Err(format!("--choose {decision}: write it as WHAT=SIDE"));
        };
        let side = match side {
            "ours" => MergeChoice::Ours,
            "theirs" => MergeChoice::Theirs,
            "both" => MergeChoice::Both,
            _ => return Err(format!("--choose {decision}: the side is ours, theirs or both")),
        };
        if let Ok(kind) = serde_json::from_value(json!(what)) {
            decisions.kinds.insert(kind, side);
        } else {
            // The id of a conflict begins with its kind; anything else is the id of an object.
            let is_conflict =
                what.split_once(':').is_some_and(|(kind, _)| serde_json::from_value::<archimate_core::merge3::MergeConflictKind>(json!(kind)).is_ok());
            let list = if is_conflict { &mut decisions.conflicts } else { &mut decisions.objects };
            list.insert(what.to_string(), side);
        }
    }
    Ok(decisions)
}

pub fn merge3(args: crate::Merge3, out: &mut dyn Write) -> Done {
    let decisions = decisions(&args)?;
    let (mut file, ours) = ModelFile::open(&args.ours)?;
    let (theirs_file, theirs) = ModelFile::open(&args.theirs)?;
    let base = if std::fs::metadata(&args.base).is_ok_and(|m| m.is_file() && m.len() == 0) {
        // Git, when the file is new on both sides.
        Model { common: Common { id: ours.common.id.clone(), ..Default::default() }, ..Default::default() }
    } else {
        ModelFile::open(&args.base)?.1
    };
    let shown = args.name.clone().unwrap_or_else(|| args.ours.display().to_string());
    let merged = merge(&base, &ours, &theirs, &decisions).map_err(|e| format!("{shown}: {e}"))?;
    let open = merged.open();

    if let Some(path) = &args.output {
        // The file of a side that is the result already stays byte for byte as it is.
        let as_it_is = |m: &Model| *m == merged.model && m.repaired.0.is_empty();
        let bytes = if as_it_is(&ours) {
            file.bytes().to_vec()
        } else if as_it_is(&theirs) {
            theirs_file.bytes().to_vec()
        } else {
            files::to_file_bytes(&merged.model).map_err(|e| format!("{shown}: {e}"))?
        };
        if args.force && files::same_file(path, &args.ours) {
            file.replace(bytes)?;
        } else {
            files::write_output(path, &bytes, args.force)?;
        }
    }

    if args.json {
        let written = args.output.as_ref().map(|p| p.display().to_string());
        to_json(out, &json!({ "written": written, "open": open, "conflicts": merged.conflicts }))?;
    } else {
        for c in &merged.conflicts {
            tell(out, c)?;
        }
        out.flush()?;
        let changes = summary(&compare(&ours, &merged.model, true).counts);
        let conflicts = if open > 0 { format!("{} to decide", text::count(open, "conflict")) } else { "no conflict to decide".into() };
        say(&format!("{}: into ours: {changes}; {conflicts}; {}", text::line(&shown), outcome(args.output.as_deref())));
    }
    for what in unknown(&decisions, &merged.conflicts) {
        say(&format!("there is no conflict {} to decide", text::line(what)));
    }
    Ok(if open > 0 { Answer::No } else { Answer::Yes })
}

fn outcome(output: Option<&Path>) -> String {
    output.map_or("nothing written (--output writes it)".into(), |path| format!("written: {}", path.display()))
}

/// Decisions about nothing: a wrong id, or a conflict that another decision settled.
fn unknown<'a>(decisions: &'a MergeDecisions, conflicts: &[MergeConflict]) -> Vec<&'a str> {
    let no_conflict = decisions.conflicts.keys().filter(|id| !conflicts.iter().any(|c| c.id == **id));
    let no_object = decisions.objects.keys().filter(|id| !conflicts.iter().any(|c| c.object_id == **id));
    no_conflict.chain(no_object).map(String::as_str).collect()
}

/// `!` before what is to decide, `*` before what was decided or needs no decision.
fn tell(out: &mut dyn Write, c: &MergeConflict) -> std::io::Result<()> {
    let sign = if c.information || c.decided { '*' } else { '!' };
    let kind = c.object_type.as_deref().map_or_else(|| word(&c.object), text::line);
    let mut line = format!("{sign} {}: {kind} {}", word(&c.kind), text::name(c.name.as_deref()));
    if let Some(view) = &c.view {
        line += &format!(" on {}", text::name(view.name.as_deref()));
    }
    if let Some(field) = &c.field {
        line += &format!(", {}", word(field));
        line += &c.key.as_deref().map(|k| format!(" {}", text::name(Some(k)))).unwrap_or_default();
    }
    writeln!(out, "{line}")?;
    let value = |v: &MergeValue| v.text.as_deref().map_or("nothing".into(), |v| format!("\"{}\"", text::clip(&text::line(v), SHOWN)));
    if [&c.base, &c.ours, &c.theirs].iter().any(|v| v.text.is_some()) {
        writeln!(out, "    base {}, ours {}, theirs {}", value(&c.base), value(&c.ours), value(&c.theirs))?;
    }
    if !c.about.is_empty() {
        let names: Vec<String> = c.about.iter().take(NAMED).map(|n| n.name.as_deref().map_or_else(|| text::line(&n.id), |n| text::name(Some(n)))).collect();
        let more = (c.about_count as usize).saturating_sub(names.len());
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        writeln!(out, "    about {}{more}", names.join(", "))?;
    }
    writeln!(out, "    taken: {}   [{}]", word(&c.chosen), text::line(&c.id))
}
