//! `beam merge3` (story 60) with the real binary: on files, and as the merge driver of a real Git.

mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use common::{beam, fixture, load, Folder};

/// The basic model with names of elements replaced.
fn renamed(names: &[(&str, &str)]) -> String {
    let mut xml = fs::read_to_string(fixture("basic.archimate")).unwrap();
    for (from, to) in names {
        let from = format!("name=\"{from}\"");
        assert!(xml.contains(&from), "{from}");
        xml = xml.replace(&from, &format!("name=\"{to}\""));
    }
    xml
}

fn names(path: &Path) -> Vec<String> {
    load(path).elements().filter_map(|e| e.common.name.clone()).collect()
}

/// Two names of elements in the basic model.
fn two() -> (String, String) {
    let all = names(&fixture("basic.archimate"));
    (all[0].clone(), all[1].clone())
}

#[test]
fn three_files_become_one() {
    let dir = Folder::new();
    let (a, b) = two();
    let base = dir.with("base", renamed(&[]));
    let ours = dir.with("ours", renamed(&[(&a, "Ours")]));
    let theirs = dir.with("theirs", renamed(&[(&b, "Theirs")]));
    let r = beam(&[&"merge3", &base, &ours, &theirs]).expect(0);
    assert!(r.out.is_empty() && r.err.contains("1 element changed; no conflict to decide; nothing written"), "{}{}", r.out, r.err);
    assert_eq!(dir.names(), ["base", "ours", "theirs"]);

    let output = dir.path("merged.archimate");
    beam(&[&"merge3", &base, &ours, &theirs, &"-o", &output]).expect(0);
    assert_eq!(names(&output)[..2], ["Ours", "Theirs"]);
    // Nothing that is there is replaced unasked, and then without anything beside it.
    assert!(beam(&[&"merge3", &base, &ours, &theirs, &"-o", &ours]).expect(2).err.contains("--force"));
    beam(&[&"merge3", &base, &ours, &theirs, &"-o", &ours, &"--force"]).expect(0);
    assert_eq!(fs::read(&ours).unwrap(), fs::read(&output).unwrap());
    assert_eq!(dir.names(), ["base", "merged.archimate", "ours", "theirs"]);

    // Only one side changed something: its file, byte for byte.
    beam(&[&"merge3", &base, &base, &theirs, &"-o", &output, &"--force"]).expect(0);
    assert_eq!(fs::read(&output).unwrap(), fs::read(&theirs).unwrap());
    // Added on both sides, so Git has no base.
    let none = dir.with("none", "");
    beam(&[&"merge3", &none, &base, &base, &"-o", &output, &"--force"]).expect(0);
    assert_eq!(fs::read(&output).unwrap(), fs::read(&base).unwrap());
    assert!(beam(&[&"merge3", &none, &base, &theirs]).expect(1).out.contains("base nothing"));
}

#[test]
fn conflicts_are_listed_and_decided() {
    let dir = Folder::new();
    let (a, b) = two();
    let base = dir.with("base", renamed(&[]));
    let ours = dir.with("ours", renamed(&[(&a, "Ours 1"), (&b, "Ours 2")]));
    let theirs = dir.with("theirs", renamed(&[(&a, "Theirs 1"), (&b, "Theirs 2")]));
    let output = dir.path("merged.archimate");

    let r = beam(&[&"merge3", &base, &ours, &theirs, &"-o", &output, &"--name", &"model.archimate"]).expect(1);
    assert_eq!(r.out.lines().filter(|l| l.starts_with("! update update: ")).count(), 2, "{}", r.out);
    assert!(r.out.contains(&format!("base \"{b}\", ours \"Ours 2\", theirs \"Theirs 2\"")), "{}", r.out);
    assert!(r.err.contains("beam: model.archimate: ") && r.err.contains("2 conflicts to decide"), "{}", r.err);
    assert_eq!(names(&output)[1], "Ours 2", "written, with what the list says");

    let json = beam(&[&"merge3", &base, &ours, &theirs, &"--json"]).expect(1).json();
    assert_eq!((json["open"].as_u64(), json["written"].is_null()), (Some(2), true));
    let first = &json["conflicts"][0];
    assert_eq!((first["kind"].as_str(), first["field"].as_str(), first["theirs"]["text"].as_str()), (Some("updateUpdate"), Some("name"), Some("Theirs 1")));
    let (id, object) = (first["id"].as_str().unwrap(), json["conflicts"][1]["objectId"].as_str().unwrap());

    let merge = |more: &[&str], code: i32| {
        let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![&"merge3", &base, &ours, &theirs, &"-o", &output, &"--force"];
        args.extend(more.iter().map(|a| a as &dyn AsRef<std::ffi::OsStr>));
        let r = beam(&args).expect(code);
        (names(&output)[..2].to_vec(), r.err)
    };
    assert_eq!(merge(&["--theirs"], 0).0, ["Theirs 1", "Theirs 2"]);
    assert_eq!(merge(&["--ours"], 0).0[1], "Ours 2");
    assert_eq!(merge(&["--choose", &format!("{id}=theirs")], 1).0, ["Theirs 1", "Ours 2"]);
    assert_eq!(merge(&["--ours", "--choose", &format!("{id}=theirs")], 0).0, ["Theirs 1", "Ours 2"]);
    assert_eq!(merge(&["--choose", "updateUpdate=theirs", "--choose", &format!("{object}=ours")], 0).0, ["Theirs 1", "Ours 2"]);
    assert!(merge(&["--choose", "id-nothing=ours"], 1).1.contains("there is no conflict id-nothing"));
    for wrong in [&["--choose", "x"][..], &["--choose", "x=mine"], &["--ours", "--theirs"]] {
        merge(wrong, 2);
    }
}

#[test]
fn what_cannot_be_merged_leaves_the_files_as_they_are() {
    let dir = Folder::new();
    let base = dir.with("base", renamed(&[]));
    let other = dir.copy("labels.archimate", "other");
    let broken = dir.with("broken", "<archimate:model");
    let before = fs::read(&base).unwrap();
    assert!(beam(&[&"merge3", &base, &base, &other, &"-o", &base, &"--force"]).expect(2).err.contains("not versions of one model"));
    for args in [[&broken, &base, &base], [&base, &broken, &base], [&base, &base, &broken], [&base, &base, &dir.path("missing")]] {
        beam(&[&"merge3", args[0], args[1], args[2], &"-o", &base, &"--force"]).expect(2);
    }
    assert_eq!(fs::read(&base).unwrap(), before);
    assert_eq!(dir.names(), ["base", "broken", "other"]);
}

/// A Git repository with the setup of `docs/cli.md`, or `None` where there is no Git.
struct Repository(Folder);

impl Repository {
    fn new() -> Option<Repository> {
        let dir = Folder::new();
        if Command::new("git").arg("--version").output().is_err() {
            eprintln!("no git here: not tested");
            return None;
        }
        let r = Repository(dir);
        let beam = env!("CARGO_BIN_EXE_beam").replace('\\', "/");
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Test"],
            &["config", "user.email", "test@example.org"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
            &["config", "merge.beam.name", "Beam's merge of ArchiMate models"],
            &["config", "merge.beam.driver", &format!("'{beam}' merge3 %O %A %B --output %A --force --name %P")],
        ] {
            r.git(args, 0);
        }
        r.commit(".gitattributes", "*.archimate merge=beam\n", "Setup");
        Some(r)
    }

    #[track_caller]
    fn git(&self, args: &[&str], code: i32) -> Output {
        let output = Command::new("git").args(args).current_dir(&self.0 .0).stdin(Stdio::null()).env("GIT_EDITOR", "true").output().unwrap();
        assert_eq!(output.status.code(), Some(code), "git {args:?}\n{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        output
    }

    fn commit(&self, file: &str, content: &str, message: &str) {
        self.0.with(file, content);
        self.git(&["add", file], 0);
        self.git(&["commit", "-q", "-m", message], 0);
    }

    fn status(&self) -> String {
        String::from_utf8(self.git(&["status", "--porcelain"], 0).stdout).unwrap()
    }
}

#[test]
fn git_merges_models_with_it() {
    let Some(r) = Repository::new() else { return };
    let (a, b) = two();
    // A name with a space and an apostrophe: Git quotes it for the shell.
    let file = "our shop's.archimate";
    let path = r.0.path(file);
    r.commit(file, &renamed(&[]), "Base");
    r.git(&["checkout", "-q", "-b", "other"], 0);
    r.commit(file, &renamed(&[(&b, "Theirs")]), "Theirs");
    r.git(&["checkout", "-q", "main"], 0);
    r.commit(file, &renamed(&[(&a, "Ours")]), "Ours");
    r.git(&["merge", "-q", "--no-edit", "other"], 0);
    assert_eq!(names(&path)[..2], ["Ours", "Theirs"]);
    assert_eq!((r.status(), r.0.names().len()), (String::new(), 3), "nothing left behind: {:?}", r.0.names());

    // A conflict: Git stops, the file opens, and the decision ends it.
    r.commit(file, &renamed(&[(&a, "Ours again"), (&b, "Theirs")]), "Ours");
    r.git(&["checkout", "-q", "other"], 0);
    r.commit(file, &renamed(&[(&a, "Theirs again"), (&b, "Theirs")]), "Theirs");
    r.git(&["checkout", "-q", "main"], 0);
    let output = r.git(&["merge", "--no-edit", "other"], 1);
    let told = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(told.contains("1 conflict to decide") && told.contains("! update update"), "{told}");
    assert_eq!(r.status(), format!("UU \"{file}\"\n"));
    assert_eq!(names(&path)[0], "Ours again");
    // The three versions, as docs/cli.md gets them.
    for (stage, name) in [(1, "base"), (2, "ours"), (3, "theirs")] {
        fs::write(r.0.path(name), r.git(&["show", &format!(":{stage}:{file}")], 0).stdout).unwrap();
    }
    beam(&[&"merge3", &r.0.path("base"), &r.0.path("ours"), &r.0.path("theirs"), &"--theirs", &"-o", &path, &"--force"]).expect(0);
    assert_eq!(names(&path)[0], "Theirs again");
    r.git(&["add", file], 0);
    r.git(&["commit", "-q", "--no-edit"], 0);

    // A file that is no model: Git leaves ours and the user decides.
    r.git(&["checkout", "-q", "-b", "broken"], 0);
    r.commit(file, "<archimate:model", "Broken");
    r.git(&["checkout", "-q", "main"], 0);
    r.commit(file, &renamed(&[(&a, "Once more")]), "Ours");
    let before = fs::read(&path).unwrap();
    r.git(&["merge", "--no-edit", "broken"], 1);
    assert_eq!(fs::read(&path).unwrap(), before);
}
