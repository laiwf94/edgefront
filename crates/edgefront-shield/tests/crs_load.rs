//! Loads the vendored OWASP Core Rule Set 4.10.0 through the SecLang parser.

use std::path::Path;

use edgefront_shield::waf::seclang::{Action, DirectiveKind, OperatorKind, Ruleset};

fn crs() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/crs"))
}

/// crs-setup.conf.example and every rules/*.conf, in the order CRS's
/// documentation loads them.
fn load() -> Ruleset {
    let mut set = Ruleset::new();
    if let Err(e) = set.add_file(crs().join("crs-setup.conf.example")) {
        panic!("crs-setup.conf.example:\n{e}");
    }
    let mut files: Vec<_> = std::fs::read_dir(crs().join("rules"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "conf"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 25, "CRS 4.10.0 has 25 rule files");
    for f in files {
        if let Err(e) = set.add_file(&f) {
            panic!("{}:\n{e}", f.display());
        }
    }
    set
}

#[test]
fn every_crs_file_loads() {
    let set = load();
    set.check().unwrap();

    // 595 SecRule and SecAction directives start rules in rules/*.conf and
    // the example setup adds one SecAction (900990). The 73 rules that
    // continue a chain nest inside the rule before them.
    assert_eq!(set.rules().count(), 596);
    assert_eq!(set.rules().map(|r| r.chain().count()).sum::<usize>(), 73);
    let markers = set
        .directives()
        .iter()
        .filter(|d| matches!(d.kind, DirectiveKind::Marker(_)))
        .count();
    assert_eq!(markers, 29);
    assert!(set.directives().iter().any(|d| matches!(
        &d.kind,
        DirectiveKind::ComponentSignature(s) if s == "OWASP_CRS/4.10.0"
    )));
}

#[test]
fn crs_rules_parse_into_what_they_say() {
    let set = load();
    let rule = set.rules().find(|r| r.id() == Some(942100)).unwrap();
    assert_eq!(rule.operator.kind, OperatorKind::DetectSqli);
    assert_eq!(rule.phase(), Some(2));
    assert!(rule.tags().any(|t| t == "attack-sqli"));
    assert!(
        rule.location
            .origin
            .ends_with("REQUEST-942-APPLICATION-ATTACK-SQLI.conf"),
        "{}",
        rule.location
    );

    // Every rule's paranoia level gate is a skipAfter to a marker.
    let skips = set
        .rules()
        .flat_map(|r| &r.actions)
        .filter(|a| matches!(a, Action::SkipAfter(_)))
        .count();
    assert!(skips > 150, "{skips}");

    // Chains nest: 920180 checks a second condition before it scores.
    let chained = set.rules().filter(|r| r.chained.is_some()).count();
    assert!(chained > 40, "{chained}");
}

/// Every operator in the CRS compiles, regexes on the regex crate's
/// linear-time engine and phrase lists from the data files beside the
/// rules, except the two libinjection ports, which have their own module.
#[test]
fn every_crs_operator_compiles() {
    use edgefront_shield::waf::operators::Matcher;

    let set = load();
    let dir = crs().join("rules");
    let mut compiled = 0;
    let mut deferred = 0;
    for rule in set.rules() {
        for r in std::iter::once(rule).chain(rule.chain()) {
            match Matcher::new(&r.operator, &dir) {
                Ok(m) => {
                    assert_eq!(m.kind(), r.operator.kind);
                    compiled += 1;
                }
                Err(e)
                    if matches!(
                        r.operator.kind,
                        OperatorKind::DetectSqli | OperatorKind::DetectXss
                    ) =>
                {
                    assert!(e.0.contains("libinjection"), "{e}");
                    deferred += 1;
                }
                Err(e) => panic!("{}: {e}", r.location),
            }
        }
    }
    assert_eq!(compiled + deferred, 596 + 73);
    assert_eq!(deferred, 4);
}
