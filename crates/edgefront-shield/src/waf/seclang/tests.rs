use super::*;

fn one(src: &str) -> DirectiveKind {
    let mut d = parse(src, "t.conf").unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(d.len(), 1, "{d:?}");
    d.remove(0).kind
}

fn rule(src: &str) -> Rule {
    match one(src) {
        DirectiveKind::Rule(r) => r,
        other => panic!("not a rule: {other:?}"),
    }
}

/// The single error `src` gives, as "line: message".
fn err(src: &str) -> String {
    let e = parse(src, "t.conf").unwrap_err();
    assert_eq!(e.0.len(), 1, "{e}");
    format!("{}: {}", e.0[0].location.line, e.0[0].message)
}

fn lit(s: &str) -> MacroString {
    MacroString::literal(s)
}

fn var(variable: Variable, key: Option<&str>) -> MacroPart {
    MacroPart::Var {
        variable,
        key: key.map(str::to_owned),
    }
}

#[test]
fn a_crs_style_rule_over_continued_lines() {
    let r = rule(concat!(
        "# comment\n",
        "\n",
        "SecRule REQUEST_COOKIES|!REQUEST_COOKIES:/__utm/|ARGS_NAMES|ARGS|XML:/* \"@rx (?i)union\\s+select\" \\\n",
        "    \"id:942100,\\\n",
        "    phase:2,\\\n",
        "    block,\\\n",
        "    capture,\\\n",
        "    t:none,t:urlDecodeUni,\\\n",
        "    msg:'SQL Injection Attack Detected via libinjection',\\\n",
        "    logdata:'Matched Data: %{TX.0} found within %{MATCHED_VAR_NAME}: %{MATCHED_VAR}',\\\n",
        "    tag:'attack-sqli',\\\n",
        "    tag:'paranoia-level/1',\\\n",
        "    ver:'OWASP_CRS/4.10.0',\\\n",
        "    severity:'CRITICAL',\\\n",
        "    setvar:'tx.sql_injection_score=+%{tx.critical_anomaly_score}',\\\n",
        "    setvar:'tx.inbound_anomaly_score_pl1=+%{tx.critical_anomaly_score}'\"\n",
    ));
    assert_eq!(r.location.line, 3);
    assert_eq!(&*r.location.origin, "t.conf");
    assert_eq!(r.id(), Some(942100));
    assert_eq!(r.phase(), Some(2));
    assert_eq!(
        r.tags().collect::<Vec<_>>(),
        ["attack-sqli", "paranoia-level/1"]
    );
    assert_eq!(
        r.msg().unwrap().as_literal(),
        Some("SQL Injection Attack Detected via libinjection")
    );
    assert_eq!(
        r.targets,
        vec![
            Target {
                variable: Variable::RequestCookies,
                selector: None,
                exclude: false,
                count: false
            },
            Target {
                variable: Variable::RequestCookies,
                selector: Some(Selector::Regex("__utm".into())),
                exclude: true,
                count: false
            },
            Target {
                variable: Variable::ArgsNames,
                selector: None,
                exclude: false,
                count: false
            },
            Target {
                variable: Variable::Args,
                selector: None,
                exclude: false,
                count: false
            },
            Target {
                variable: Variable::Xml,
                selector: Some(Selector::Key("/*".into())),
                exclude: false,
                count: false
            },
        ]
    );
    assert_eq!(
        r.operator,
        Operator {
            kind: OperatorKind::Rx,
            negated: false,
            argument: lit("(?i)union\\s+select"),
        }
    );
    assert!(r.actions.contains(&Action::Transform(Transform::None)));
    assert!(
        r.actions
            .contains(&Action::Transform(Transform::UrlDecodeUni))
    );
    assert!(r.actions.contains(&Action::Severity(2)));
    assert!(r.actions.contains(&Action::Disruptive(Disruptive::Block)));
    assert!(r.actions.contains(&Action::Ver("OWASP_CRS/4.10.0".into())));
    assert!(r.actions.contains(&Action::SetVar(SetVar {
        collection: Variable::Tx,
        name: lit("sql_injection_score"),
        op: SetVarOp::Add(MacroString {
            parts: vec![var(Variable::Tx, Some("critical_anomaly_score"))]
        }),
    })));
    let logdata = r
        .actions
        .iter()
        .find_map(|a| match a {
            Action::LogData(m) => Some(m),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        logdata.parts,
        vec![
            MacroPart::Literal("Matched Data: ".into()),
            var(Variable::Tx, Some("0")),
            MacroPart::Literal(" found within ".into()),
            var(Variable::MatchedVarName, None),
            MacroPart::Literal(": ".into()),
            var(Variable::MatchedVar, None),
        ]
    );
    assert!(logdata.has_macros());
    assert_eq!(logdata.as_literal(), None);
    assert_eq!(
        logdata.to_string(),
        "Matched Data: %{TX.0} found within %{MATCHED_VAR_NAME}: %{MATCHED_VAR}"
    );
}

#[test]
fn errors_name_the_physical_line_of_the_action() {
    let src = concat!(
        "SecRule ARGS \"@rx a\" \\\n",
        "    \"id:1,\\\n",
        "    phase:2,\\\n",
        "    t:lowercaes,\\\n",
        "    pass\"\n",
    );
    assert_eq!(err(src), "4: unsupported transformation lowercaes");
    let e = parse(src, "rules/x.conf").unwrap_err();
    assert_eq!(
        e.to_string(),
        "rules/x.conf:4: unsupported transformation lowercaes"
    );
}

#[test]
fn every_error_in_a_file_is_reported() {
    let e = parse(
        "SecFoo bar\nSecRule ARGS \"@rx a\" \"id:1,pass\"\nSecRule NOPE \"@rx a\" \"id:2\"\n",
        "t.conf",
    )
    .unwrap_err();
    assert_eq!(e.0.len(), 2);
    assert_eq!(e.0[0].location.line, 1);
    assert_eq!(e.0[0].message, "unsupported directive SecFoo");
    assert_eq!(e.0[1].location.line, 3);
    assert_eq!(e.0[1].message, "unsupported variable NOPE");
    assert_eq!(
        e.to_string(),
        "t.conf:1: unsupported directive SecFoo\nt.conf:3: unsupported variable NOPE"
    );
}

#[test]
fn lexing() {
    // CRLF line ends, a quoted argument with an escaped quote, single
    // quotes, and a comment that continues onto the next line.
    let r = rule(
        "# a \\\ncontinued comment\r\nSecRule ARGS '@rx a\\'b' \"id:1,msg:'say \\\"hi\\\"',pass\"\r\n",
    );
    assert_eq!(r.location.line, 3);
    assert_eq!(r.operator.argument, lit("a'b"));
    assert_eq!(r.msg().unwrap().as_literal(), Some("say \"hi\""));
    // Other backslashes are kept for the regex.
    let r = rule(r#"SecRule ARGS "@rx \d+\\" "id:1,pass""#);
    assert_eq!(r.operator.argument, lit(r"\d+\"));
    let r = rule(r#"SecRule ARGS "@rx a\\b\c" "id:1,pass""#);
    assert_eq!(r.operator.argument, lit(r"a\b\c"));
    // A continuation at the end of the file.
    let r = rule("SecAction \"id:1,pass\" \\");
    assert_eq!(r.id(), Some(1));
    // Directive names ignore case.
    assert!(matches!(one("secmarker END"), DirectiveKind::Marker(m) if m == "END"));
    assert_eq!(
        err("SecRule ARGS \"@rx a"),
        "1: argument has no closing quote"
    );
    assert_eq!(
        err("\n  SecRule ARGS\\\n 'x"),
        "3: argument has no closing quote"
    );
}

#[test]
fn sec_action_is_an_unconditional_rule() {
    let r =
        rule("SecAction \"id:900990,phase:1,pass,t:none,nolog,setvar:tx.crs_setup_version=4100\"");
    assert!(r.targets.is_empty());
    assert_eq!(r.operator.kind, OperatorKind::UnconditionalMatch);
    assert!(r.actions.contains(&Action::NoLog));
    assert!(r.actions.contains(&Action::SetVar(SetVar {
        collection: Variable::Tx,
        name: lit("crs_setup_version"),
        op: SetVarOp::Set(lit("4100")),
    })));
    assert_eq!(
        err("SecAction"),
        "1: SecAction takes one argument: its actions"
    );
    assert_eq!(
        err("SecAction a b"),
        "1: SecAction takes one argument: its actions"
    );
}

#[test]
fn rules_need_one_id() {
    assert_eq!(err("SecRule ARGS \"@rx a\" \"pass\""), "1: rule has no id");
    assert_eq!(err("SecRule ARGS \"@rx a\""), "1: rule has no id");
    assert_eq!(
        err("SecRule ARGS \"@rx a\" \"id:1,id:2\""),
        "1: rule has more than one id"
    );
    assert_eq!(err("SecAction \"id:0\""), "1: rule id 0 is not allowed");
    assert_eq!(err("SecAction \"id:x\""), "1: \"x\" is not a rule id");
    assert_eq!(err("SecAction \"id\""), "1: id needs a value");
    assert_eq!(
        err("SecRule ARGS"),
        "1: SecRule takes two or three arguments: variables, operator and actions"
    );
}

#[test]
fn chains_nest() {
    let d = parse(
        concat!(
            "SecRule REQUEST_METHOD \"@streq POST\" \"id:1,phase:1,deny,chain\"\n",
            "    SecRule &REQUEST_HEADERS:Content-Length \"@eq 0\" \"t:none,chain\"\n",
            "        SecRule REQUEST_HEADERS:Content-Type \"!@rx ^text/\" \"setvar:tx.x=1\"\n",
            "SecMarker after\n",
        ),
        "t.conf",
    )
    .unwrap();
    assert_eq!(d.len(), 2);
    assert_eq!(d[0].location.line, 1);
    let DirectiveKind::Rule(r) = &d[0].kind else {
        panic!()
    };
    let chain: Vec<_> = r.chain().collect();
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0].location.line, 2);
    assert_eq!(chain[0].id(), None);
    assert_eq!(chain[0].phase(), None);
    assert_eq!(
        chain[0].targets,
        vec![Target {
            variable: Variable::RequestHeaders,
            selector: Some(Selector::Key("Content-Length".into())),
            exclude: false,
            count: true,
        }]
    );
    assert_eq!(chain[1].location.line, 3);
    assert!(chain[1].operator.negated);
    assert!(chain[1].chained.is_none());
}

#[test]
fn chain_errors() {
    assert_eq!(
        err("SecRule ARGS \"@rx a\" \"id:1,chain\"\nSecRule ARGS \"@rx b\" \"id:2\""),
        "2: id can only be on the rule that starts a chain"
    );
    assert_eq!(
        err("SecRule ARGS \"@rx a\" \"id:1,chain\"\nSecRule ARGS \"@rx b\" \"deny\""),
        "2: deny can only be on the rule that starts a chain"
    );
    assert_eq!(
        err("SecRule ARGS \"@rx a\" \"id:1,chain\"\nSecAction \"nolog\""),
        "2: a chain continues with SecRule, not SecAction"
    );
    assert_eq!(
        err("SecRule ARGS \"@rx a\" \"id:7,chain\""),
        "1: rule id 7 ends with chain but the file ends before the next SecRule"
    );
    let e = parse(
        "SecRule ARGS \"@rx a\" \"id:7,chain\"\nSecMarker m\n",
        "t.conf",
    )
    .unwrap_err();
    assert_eq!(e.0.len(), 1);
    assert_eq!(
        e.0[0].message,
        "rule id 7 ends with chain but the next directive is SecMarker, not SecRule"
    );
    // A chain whose starter failed does not leave its children dangling.
    assert_eq!(
        err("SecRule ARGS \"@rx a\" \"chain\"\nSecRule ARGS \"@rx b\" \"t:none\""),
        "1: rule has no id"
    );
    // ... however deep it goes, and the next directive is read normally.
    let e = parse(
        concat!(
            "SecRule ARGS \"@rx a\" \"chain\"\n",
            "SecRule ARGS \"@rx b\" \"t:none,CHAIN\"\n",
            "SecRule ARGS \"@rx c\"\n",
            "SecRule ARGS \"@rx d\" \"id:1,pass\"\n",
            "SecRule ARGS \"@rx a\" \"id:1,id:2,chain\"\n",
            "SecMarker m\n",
            "SecFoo\n",
        ),
        "t.conf",
    )
    .unwrap_err();
    let lines: Vec<_> =
        e.0.iter()
            .map(|e| (e.location.line, e.message.as_str()))
            .collect();
    assert_eq!(
        lines,
        [
            (1, "rule has no id"),
            (5, "rule has more than one id"),
            (7, "unsupported directive SecFoo"),
        ]
    );
    let r = Rule {
        location: Location {
            origin: Arc::from("x"),
            line: 9,
        },
        targets: Vec::new(),
        operator: Operator {
            kind: OperatorKind::NoMatch,
            negated: false,
            argument: MacroString::default(),
        },
        actions: Vec::new(),
        chained: None,
    };
    assert_eq!(describe(&r), "at line 9");
}

#[test]
fn targets() {
    let r = rule(
        "SecRule \"ARGS:'foo bar'|TX:/^(a|b)_/|!ARGS:/x\\/y/|&ARGS|REQUEST_HEADERS:User-Agent\" \"@rx a\" \"id:1\"",
    );
    let sel: Vec<_> = r.targets.iter().map(|t| t.selector.clone()).collect();
    assert_eq!(
        sel,
        vec![
            Some(Selector::Key("foo bar".into())),
            Some(Selector::Regex("^(a|b)_".into())),
            Some(Selector::Regex("x\\/y".into())),
            None,
            Some(Selector::Key("User-Agent".into())),
        ]
    );
    assert!(r.targets[3].count);
    assert!(r.targets[2].exclude);
    assert_eq!(
        err("SecRule ARGS|FOO \"@rx a\" \"id:1\""),
        "1: unsupported variable FOO"
    );
    assert_eq!(
        err("SecRule REQUEST_URI:x \"@rx a\" \"id:1\""),
        "1: REQUEST_URI holds one value and takes no key"
    );
    assert_eq!(
        err("SecRule ARGS: \"@rx a\" \"id:1\""),
        "1: empty key on ARGS"
    );
    assert_eq!(
        err("SecRule ARGS|| \"@rx a\" \"id:1\""),
        "1: empty variable"
    );
    assert_eq!(
        err("SecRule !ARGS \"@rx a\" \"id:1\""),
        "1: !ARGS excludes nothing: name a key"
    );
    assert_eq!(
        err("SecRule &REQUEST_URI \"@rx a\" \"id:1\""),
        "1: &REQUEST_URI counts a variable that holds one value"
    );
    assert_eq!(
        err("SecRule !ARGS:a \"@rx a\" \"id:1\""),
        "1: the variable list only excludes"
    );
}

#[test]
fn operators() {
    let op = |s: &str| rule(&format!("SecRule ARGS \"{s}\" \"id:1\"")).operator;
    assert_eq!(op("^foo$").kind, OperatorKind::Rx);
    assert_eq!(op("^foo$").argument, lit("^foo$"));
    let o = op("!bar");
    assert!(o.negated);
    assert_eq!(o.argument, lit("bar"));
    let o = op("@pmFromFile scanners-user-agents.data");
    assert_eq!(o.kind, OperatorKind::PmFromFile);
    assert_eq!(op("@pmf x.data").kind, OperatorKind::PmFromFile);
    assert_eq!(op("@ipMatchF x.data").kind, OperatorKind::IpMatchFromFile);
    assert_eq!(op("@detectSQLi").kind, OperatorKind::DetectSqli);
    let o = op("!@within %{tx.allowed_methods}");
    assert_eq!(o.kind, OperatorKind::Within);
    assert!(o.negated);
    assert_eq!(
        o.argument.parts,
        vec![var(Variable::Tx, Some("allowed_methods"))]
    );
    // Regexes are literal even with a macro-like piece.
    assert_eq!(op("@rx %{x").argument, lit("%{x"));
    assert_eq!(op("@ge   5").argument, lit("5"));
    assert_eq!(
        err("SecRule ARGS \"@rbl x\" \"id:1\""),
        "1: unsupported operator @rbl"
    );
    assert_eq!(
        err("SecRule ARGS \"@detectXSS x\" \"id:1\""),
        "1: @detectXSS takes no argument"
    );
    assert_eq!(
        err("SecRule ARGS \"@rx\" \"id:1\""),
        "1: @rx needs an argument"
    );
    assert_eq!(
        err("SecRule ARGS \"@eq %{tx.a\" \"id:1\""),
        "1: macro %{ has no closing }"
    );
    for kind in OperatorKind::ALL {
        assert_eq!(OperatorKind::from_name(kind.name()), Some(*kind));
        assert_eq!(kind.to_string(), kind.name());
    }
}

#[test]
fn macros() {
    let m = parse_macros("a%{REQUEST_HEADERS.Host}b%{remote_addr}%{rule.id}").unwrap();
    assert_eq!(
        m.parts,
        vec![
            MacroPart::Literal("a".into()),
            var(Variable::RequestHeaders, Some("host")),
            MacroPart::Literal("b".into()),
            var(Variable::RemoteAddr, None),
            var(Variable::Rule, Some("id")),
        ]
    );
    assert_eq!(
        m.to_string(),
        "a%{REQUEST_HEADERS.host}b%{REMOTE_ADDR}%{RULE.id}"
    );
    assert_eq!(parse_macros("").unwrap(), MacroString::default());
    assert_eq!(MacroString::default().as_literal(), Some(""));
    assert!(!lit("x").has_macros());
    assert_eq!(
        parse_macros("x%{nope}").unwrap_err(),
        (1, "macro names unknown variable \"nope\"".to_owned())
    );
    assert_eq!(
        parse_macros("%{remote_addr.x}").unwrap_err().1,
        "macro %{remote_addr.x}: REMOTE_ADDR holds one value and takes no key"
    );
    assert_eq!(
        parse_macros("%{tx.}").unwrap_err().1,
        "macro %{tx.} has an empty key"
    );
    assert_eq!(
        err("SecAction \"id:1,msg:'%{nope}'\""),
        "1: msg: macro names unknown variable \"nope\""
    );
}

#[test]
fn actions() {
    let r = rule(concat!(
        "SecAction \"id:1,phase:request,allow:phase,status:403,rev:2,maturity:9,accuracy:1,",
        "severity:5,log,auditlog,noauditlog,capture,multiMatch,skip:2,",
        "setvar:!tx.gone,setvar:tx.flag,setvar:'tx.n=-3',setvar:'tx.%{rule.id}_x=y',",
        "expirevar:ip.block=60,initcol:ip=%{remote_addr}_%{tx.ua_hash},",
        "setuid:%{tx.user},setsid:%{request_cookies.sid}\"",
    ));
    let a = &r.actions;
    assert!(a.contains(&Action::Phase(2)));
    assert!(a.contains(&Action::Disruptive(Disruptive::Allow(AllowScope::Phase))));
    assert!(a.contains(&Action::Status(403)));
    assert!(a.contains(&Action::Rev("2".into())));
    assert!(a.contains(&Action::Maturity(9)));
    assert!(a.contains(&Action::Accuracy(1)));
    assert!(a.contains(&Action::Severity(5)));
    for flag in [
        Action::Log,
        Action::AuditLog,
        Action::NoAuditLog,
        Action::Capture,
        Action::MultiMatch,
        Action::Skip(2),
    ] {
        assert!(a.contains(&flag), "{flag:?}");
    }
    assert!(a.contains(&Action::SetVar(SetVar {
        collection: Variable::Tx,
        name: lit("gone"),
        op: SetVarOp::Delete,
    })));
    assert!(a.contains(&Action::SetVar(SetVar {
        collection: Variable::Tx,
        name: lit("flag"),
        op: SetVarOp::Set(lit("1")),
    })));
    assert!(a.contains(&Action::SetVar(SetVar {
        collection: Variable::Tx,
        name: lit("n"),
        op: SetVarOp::Sub(lit("3")),
    })));
    assert!(a.contains(&Action::SetVar(SetVar {
        collection: Variable::Tx,
        name: MacroString {
            parts: vec![
                var(Variable::Rule, Some("id")),
                MacroPart::Literal("_x".into())
            ]
        },
        op: SetVarOp::Set(lit("y")),
    })));
    assert!(a.contains(&Action::ExpireVar {
        collection: Variable::Ip,
        name: lit("block"),
        seconds: lit("60"),
    }));
    assert!(a.iter().any(|x| matches!(
        x,
        Action::InitCol { collection: Variable::Ip, key } if key.parts.len() == 3
    )));
    assert!(a.iter().any(|x| matches!(x, Action::SetUid(_))));
    assert!(a.iter().any(|x| matches!(x, Action::SetSid(_))));

    let flow = |s: &str| rule(&format!("SecAction \"id:1,{s}\"")).actions[1].clone();
    assert_eq!(
        flow("allow"),
        Action::Disruptive(Disruptive::Allow(AllowScope::All))
    );
    assert_eq!(
        flow("allow:REQUEST"),
        Action::Disruptive(Disruptive::Allow(AllowScope::Request))
    );
    assert_eq!(flow("deny"), Action::Disruptive(Disruptive::Deny));
    assert_eq!(flow("drop"), Action::Disruptive(Disruptive::Drop));
    assert_eq!(flow("pass"), Action::Disruptive(Disruptive::Pass));
    assert_eq!(
        flow("redirect:'http://%{request_headers.host}/'"),
        Action::Disruptive(Disruptive::Redirect(MacroString {
            parts: vec![
                MacroPart::Literal("http://".into()),
                var(Variable::RequestHeaders, Some("host")),
                MacroPart::Literal("/".into()),
            ]
        }))
    );
    assert_eq!(flow("phase:response"), Action::Phase(4));
    assert_eq!(flow("phase:logging"), Action::Phase(5));
    assert_eq!(flow("phase:3"), Action::Phase(3));
    assert_eq!(flow("severity:'emergency'"), Action::Severity(0));
    assert_eq!(flow("severity:7"), Action::Severity(7));
    assert_eq!(flow("skipAfter:END"), Action::SkipAfter("END".into()));
    assert_eq!(
        flow("t:normalisePath"),
        Action::Transform(Transform::NormalizePath)
    );
    assert_eq!(
        flow("msg:'it\\'s \\\\ \\d'"),
        Action::Msg(lit("it's \\ \\d"))
    );
}

#[test]
fn action_errors() {
    let e = |s: &str| err(&format!("SecAction \"id:1,{s}\""));
    assert_eq!(
        e("phase:6"),
        "1: phase is 1 to 5, request, response or logging, not \"6\""
    );
    assert_eq!(
        e("severity:8"),
        "1: severity is 0 to 7 or a name like CRITICAL, not \"8\""
    );
    assert_eq!(e("maturity:0"), "1: maturity is 1 to 9, not \"0\"");
    assert_eq!(e("status:99"), "1: status \"99\" is not an HTTP status");
    assert_eq!(
        e("allow:all"),
        "1: allow takes phase or request, not \"all\""
    );
    assert_eq!(e("deny:1"), "1: deny takes no value");
    assert_eq!(e("skip:0"), "1: skip \"0\" is not a positive number");
    assert_eq!(e("skipAfter:"), "1: skipAfter needs a marker");
    assert_eq!(e("exec:/bin/sh"), "1: unsupported action exec");
    assert_eq!(e("msg"), "1: msg needs a value");
    assert_eq!(
        e("msg:'open"),
        "1: quoted action value has no closing quote"
    );
    assert_eq!(
        e("msg:'a'b"),
        "1: msg: quoted action value has text after its closing quote"
    );
    assert_eq!(
        e("msg:'a'b'c'"),
        "1: msg: quoted action value has text after its closing quote"
    );
    assert_eq!(e("setvar:tx"), "1: \"tx\" is not collection.name");
    assert_eq!(e("setvar:tx.=1"), "1: \"tx.\" has an empty name");
    assert_eq!(
        e("setvar:args.a=1"),
        "1: \"args\" is not a collection rules can write (TX, IP, GLOBAL, SESSION, USER, RESOURCE)"
    );
    assert_eq!(e("setvar:tx.a=%{x"), "1: setvar: macro %{ has no closing }");
    assert_eq!(
        e("setvar:'tx.%{nope}=1'"),
        "1: macro names unknown variable \"nope\""
    );
    assert_eq!(e("expirevar:ip.a"), "1: expirevar \"ip.a\" has no =seconds");
    assert_eq!(e("initcol:ip"), "1: initcol \"ip\" has no =key");
    assert_eq!(
        e("initcol:tx=a"),
        "1: initcol cannot open TX, which every transaction has"
    );
    assert_eq!(e("t:nope"), "1: unsupported transformation nope");
    // Empty pieces between commas are skipped, as ModSecurity does.
    let r = rule("SecAction \"id:1, ,pass,\"");
    assert_eq!(r.actions.len(), 2);
}

#[test]
fn ctl() {
    let c = |s: &str| match rule(&format!("SecAction \"id:1,ctl:{s}\"")).actions[1].clone() {
        Action::Ctl(c) => c,
        other => panic!("{other:?}"),
    };
    assert_eq!(c("auditEngine=Off"), Ctl::AuditEngine("Off".into()));
    assert_eq!(c("auditLogParts=+E"), Ctl::AuditLogParts("+E".into()));
    assert_eq!(
        c("forceRequestBodyVariable=On"),
        Ctl::ForceRequestBodyVariable(true)
    );
    assert_eq!(c("requestBodyAccess=off"), Ctl::RequestBodyAccess(false));
    assert_eq!(c("requestBodyLimit=1000"), Ctl::RequestBodyLimit(1000));
    for (v, p) in [
        ("URLENCODED", BodyProcessor::UrlEncoded),
        ("multipart", BodyProcessor::Multipart),
        ("XML", BodyProcessor::Xml),
        ("JSON", BodyProcessor::Json),
    ] {
        assert_eq!(
            c(&format!("requestBodyProcessor={v}")),
            Ctl::RequestBodyProcessor(p)
        );
    }
    assert_eq!(
        c("ruleEngine=DetectionOnly"),
        Ctl::RuleEngine(EngineMode::DetectionOnly)
    );
    assert_eq!(
        c("ruleRemoveById=920420"),
        Ctl::RuleRemoveById(IdRange {
            start: 920420,
            end: 920420
        })
    );
    assert_eq!(
        c("ruleRemoveById=1-9"),
        Ctl::RuleRemoveById(IdRange { start: 1, end: 9 })
    );
    assert_eq!(
        c("ruleRemoveByTag=OWASP_CRS"),
        Ctl::RuleRemoveByTag("OWASP_CRS".into())
    );
    assert_eq!(c("ruleRemoveByMsg=m"), Ctl::RuleRemoveByMsg("m".into()));
    let args_fbclid = Target {
        variable: Variable::Args,
        selector: Some(Selector::Key("fbclid".into())),
        exclude: false,
        count: false,
    };
    assert_eq!(
        c("ruleRemoveTargetById=942440;ARGS:fbclid"),
        Ctl::RuleRemoveTargetById(
            IdRange {
                start: 942440,
                end: 942440
            },
            args_fbclid.clone()
        )
    );
    assert_eq!(
        c("ruleRemoveTargetByTag=xss;ARGS:fbclid"),
        Ctl::RuleRemoveTargetByTag("xss".into(), args_fbclid.clone())
    );
    assert_eq!(
        c("ruleRemoveTargetByMsg=m;ARGS:fbclid"),
        Ctl::RuleRemoveTargetByMsg("m".into(), args_fbclid)
    );

    let e = |s: &str| err(&format!("SecAction \"id:1,ctl:{s}\""));
    assert_eq!(e("ruleEngine"), "1: ctl \"ruleEngine\" has no =value");
    assert_eq!(
        e("ruleEngine=maybe"),
        "1: \"maybe\" is not On, Off or DetectionOnly"
    );
    assert_eq!(e("requestBodyAccess=yes"), "1: \"yes\" is not On or Off");
    assert_eq!(
        e("requestBodyLimit=x"),
        "1: ctl:requestBodyLimit \"x\" is not a number"
    );
    assert_eq!(
        e("requestBodyProcessor=YAML"),
        "1: unsupported request body processor YAML"
    );
    assert_eq!(e("ruleRemoveById=9-1"), "1: id range 9-1 runs backwards");
    assert_eq!(
        e("ruleRemoveTargetById=1"),
        "1: ctl:ruleRemoveTargetById \"1\" has no ;VARIABLE"
    );
    assert_eq!(
        e("ruleRemoveTargetById=1;!ARGS:a"),
        "1: ctl:ruleRemoveTargetById names a variable without ! or &"
    );
    assert_eq!(
        e("ruleRemoveTargetById=1;NOPE"),
        "1: unsupported variable NOPE"
    );
    assert_eq!(e("debugLogLevel=9"), "1: unsupported ctl debugLogLevel");
}

#[test]
fn default_actions() {
    let DirectiveKind::DefaultAction(a) = one("SecDefaultAction \"phase:1,log,auditlog,pass\"")
    else {
        panic!()
    };
    assert_eq!(a.len(), 4);
    assert_eq!(
        err("SecDefaultAction \"phase:1,id:3,pass\""),
        "1: id is not allowed in SecDefaultAction"
    );
    assert_eq!(
        err("SecDefaultAction \"log,pass\""),
        "1: SecDefaultAction needs a phase"
    );
    assert_eq!(
        err("SecDefaultAction \"phase:2,log\""),
        "1: SecDefaultAction needs a disruptive action"
    );
    assert_eq!(
        err("SecDefaultAction a b"),
        "1: SecDefaultAction takes one argument: its actions"
    );
}

#[test]
fn rule_updates_and_removals() {
    assert_eq!(
        one("SecRuleRemoveById 942100 \"920000-920999\" 1"),
        DirectiveKind::RemoveById(vec![
            IdRange {
                start: 942100,
                end: 942100
            },
            IdRange {
                start: 920000,
                end: 920999
            },
            IdRange { start: 1, end: 1 },
        ])
    );
    assert_eq!(
        one("SecRuleRemoveById \"1 2\""),
        DirectiveKind::RemoveById(vec![
            IdRange { start: 1, end: 1 },
            IdRange { start: 2, end: 2 }
        ])
    );
    assert_eq!(
        err("SecRuleRemoveById"),
        "1: SecRuleRemoveById takes one or more ids or ranges"
    );
    assert_eq!(err("SecRuleRemoveById 1 x"), "1: \"x\" is not a rule id");
    assert_eq!(
        one("SecRuleRemoveByTag attack-php"),
        DirectiveKind::RemoveByTag("attack-php".into())
    );
    assert_eq!(
        one("SecRuleRemoveByMsg 'a msg'"),
        DirectiveKind::RemoveByMsg("a msg".into())
    );
    assert_eq!(
        err("SecRuleRemoveByTag"),
        "1: SecRuleRemoveByTag takes one argument: a tag"
    );

    let not_foo = Target {
        variable: Variable::Args,
        selector: Some(Selector::Key("foo".into())),
        exclude: true,
        count: false,
    };
    assert_eq!(
        one("SecRuleUpdateTargetById 942430 \"!ARGS:foo\""),
        DirectiveKind::UpdateTargetById {
            ids: vec![IdRange {
                start: 942430,
                end: 942430
            }],
            targets: vec![not_foo.clone()],
            replaced: None,
        }
    );
    let DirectiveKind::UpdateTargetById { replaced, .. } =
        one("SecRuleUpdateTargetById 1-2 ARGS:a ARGS")
    else {
        panic!()
    };
    assert_eq!(replaced.unwrap()[0].variable, Variable::Args);
    assert_eq!(
        one("SecRuleUpdateTargetByTag attack-sqli \"!ARGS:foo\""),
        DirectiveKind::UpdateTargetByTag {
            tag: "attack-sqli".into(),
            targets: vec![not_foo.clone()],
            replaced: None,
        }
    );
    assert_eq!(
        one("SecRuleUpdateTargetByMsg 'm' \"!ARGS:foo\""),
        DirectiveKind::UpdateTargetByMsg {
            msg: "m".into(),
            targets: vec![not_foo],
            replaced: None,
        }
    );
    assert_eq!(
        err("SecRuleUpdateTargetById 1"),
        "1: SecRuleUpdateTargetById takes two or three arguments: the rules, the variables and what they replace"
    );
    assert_eq!(err("SecRuleUpdateTargetById ' ' ARGS"), "1: no rule id");
    assert_eq!(
        err("SecRuleUpdateTargetById z ARGS"),
        "1: \"z\" is not a rule id"
    );

    assert_eq!(
        one("SecRuleUpdateActionById 949110 \"t:none,deny,status:404\""),
        DirectiveKind::UpdateActionById {
            id: 949110,
            offset: None,
            actions: vec![
                Action::Transform(Transform::None),
                Action::Disruptive(Disruptive::Deny),
                Action::Status(404),
            ],
        }
    );
    let DirectiveKind::UpdateActionById { offset, .. } =
        one("SecRuleUpdateActionById 1:2 \"nolog\"")
    else {
        panic!()
    };
    assert_eq!(offset, Some(2));
    assert_eq!(
        err("SecRuleUpdateActionById 1:x \"nolog\""),
        "1: chain offset is not a number"
    );
    assert_eq!(
        err("SecRuleUpdateActionById 1 \"phase:2\""),
        "1: SecRuleUpdateActionById cannot change a rule's phase"
    );
    assert_eq!(
        err("SecRuleUpdateActionById 1"),
        "1: SecRuleUpdateActionById takes two arguments: the rule id and its actions"
    );
}

#[test]
fn settings() {
    let s = |src: &str| match one(src) {
        DirectiveKind::Setting(s) => s,
        other => panic!("{other:?}"),
    };
    assert_eq!(s("SecRuleEngine On"), Setting::RuleEngine(EngineMode::On));
    assert_eq!(s("SecRuleEngine off"), Setting::RuleEngine(EngineMode::Off));
    assert_eq!(
        s("SecRequestBodyAccess On"),
        Setting::RequestBodyAccess(true)
    );
    assert_eq!(
        s("SecResponseBodyAccess Off"),
        Setting::ResponseBodyAccess(false)
    );
    assert_eq!(
        s("SecRequestBodyLimit 13107200"),
        Setting::RequestBodyLimit(13107200)
    );
    assert_eq!(
        s("SecRequestBodyNoFilesLimit 131072"),
        Setting::RequestBodyNoFilesLimit(131072)
    );
    assert_eq!(
        s("SecRequestBodyInMemoryLimit 1"),
        Setting::RequestBodyInMemoryLimit(1)
    );
    assert_eq!(
        s("SecResponseBodyLimit 524288"),
        Setting::ResponseBodyLimit(524288)
    );
    assert_eq!(
        s("SecCollectionTimeout 600"),
        Setting::CollectionTimeout(600)
    );
    assert_eq!(
        s("SecRequestBodyLimitAction Reject"),
        Setting::RequestBodyLimitAction(LimitAction::Reject)
    );
    assert_eq!(
        s("SecResponseBodyLimitAction ProcessPartial"),
        Setting::ResponseBodyLimitAction(LimitAction::ProcessPartial)
    );
    assert_eq!(
        s("SecResponseBodyMimeType text/plain \"text/HTML text/xml\""),
        Setting::ResponseBodyMimeType(vec![
            "text/plain".into(),
            "text/html".into(),
            "text/xml".into()
        ])
    );
    assert_eq!(s("SecArgumentSeparator ;"), Setting::ArgumentSeparator(';'));
    assert_eq!(
        one("SecComponentSignature \"OWASP_CRS/4.10.0\""),
        DirectiveKind::ComponentSignature("OWASP_CRS/4.10.0".into())
    );
    assert_eq!(
        one("SecAuditLogParts ABIJDEFHZ"),
        DirectiveKind::Ignored("SecAuditLogParts".into())
    );
    assert_eq!(
        one("secdebuglog /dev/null"),
        DirectiveKind::Ignored("secdebuglog".into())
    );

    assert_eq!(
        err("SecRuleEngine Maybe"),
        "1: \"Maybe\" is not On, Off or DetectionOnly"
    );
    assert_eq!(err("SecRequestBodyAccess 1"), "1: \"1\" is not On or Off");
    assert_eq!(err("SecRequestBodyLimit -1"), "1: \"-1\" is not a number");
    assert_eq!(
        err("SecRequestBodyLimitAction Drop"),
        "1: \"Drop\" is not Reject or ProcessPartial"
    );
    assert_eq!(
        err("SecResponseBodyMimeType"),
        "1: SecResponseBodyMimeType takes one or more types"
    );
    assert_eq!(
        err("SecArgumentSeparator &&"),
        "1: the argument separator is one character"
    );
    assert_eq!(err("SecMarker ''"), "1: marker name is empty");
    assert_eq!(
        err("SecMarker"),
        "1: SecMarker takes one argument: the marker's name"
    );
}

#[test]
fn include_needs_a_file() {
    assert_eq!(
        err("Include other.conf"),
        "1: Include needs a file to resolve against; load it with Ruleset::add_file"
    );
}

#[test]
fn names_round_trip() {
    for v in Variable::ALL {
        assert_eq!(Variable::from_name(v.name()), Some(*v));
        assert_eq!(
            Variable::from_name(&v.name().to_ascii_lowercase()),
            Some(*v)
        );
        if v.is_writable() {
            assert!(v.is_collection(), "{v}");
        }
    }
    for t in Transform::ALL {
        assert_eq!(Transform::from_name(t.name()), Some(*t));
        assert_eq!(t.to_string(), t.name());
    }
    assert_eq!(
        Transform::from_name("normalisePathWin"),
        Some(Transform::NormalizePathWin)
    );
    assert_eq!(Variable::from_name("NOPE"), None);
    assert!(IdRange { start: 3, end: 5 }.contains(4));
    assert!(!IdRange { start: 3, end: 5 }.contains(6));
}

#[test]
fn ruleset_rejects_duplicate_ids_across_files() {
    let mut set = Ruleset::new();
    set.add_str("SecAction \"id:1,pass\"", "a.conf").unwrap();
    let e = set
        .add_str(
            "SecMarker m\nSecAction \"id:2,pass\"\nSecAction \"id:1,pass\"",
            "b.conf",
        )
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "b.conf:3: rule id 1 is already used at a.conf:1"
    );
    // Nothing of b.conf was added.
    assert_eq!(set.directives().len(), 1);
    let e = set
        .add_str("SecAction \"id:5,pass\"\nSecAction \"id:5,pass\"", "c.conf")
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "c.conf:2: rule id 5 is already used at c.conf:1"
    );
    assert!(set.add_str("SecNope", "d.conf").is_err());
}

#[test]
fn ruleset_checks_skip_after_targets() {
    let mut set = Ruleset::new();
    set.add_str(
        concat!(
            "SecAction \"id:1,pass,skipAfter:END\"\n",
            "SecAction \"id:2,pass,skipAfter:3\"\n",
            "SecAction \"id:3,pass\"\n",
            "SecMarker END\n",
        ),
        "a.conf",
    )
    .unwrap();
    set.check().unwrap();
    set.add_str(
        "SecAction \"id:4,pass,skipAfter:END\"\nSecAction \"id:5,pass,skipAfter:NOWHERE\"",
        "b.conf",
    )
    .unwrap();
    let e = set.check().unwrap_err();
    assert_eq!(
        e.to_string(),
        "b.conf:1: skipAfter:END names no SecMarker or rule after this rule\n\
         b.conf:2: skipAfter:NOWHERE names no SecMarker or rule after this rule"
    );
    assert_eq!(set.rules().count(), 5);
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "edgefront-shield-seclang-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn ruleset_follows_includes() {
    let dir = scratch("include");
    std::fs::create_dir_all(dir.join("rules")).unwrap();
    std::fs::write(
        dir.join("main.conf"),
        "SecRuleEngine On\nInclude rules/*.conf\nInclude 'tail.conf'\n",
    )
    .unwrap();
    std::fs::write(dir.join("rules/b.conf"), "SecAction \"id:2,pass\"\n").unwrap();
    std::fs::write(dir.join("rules/a.conf"), "SecAction \"id:1,pass\"\n").unwrap();
    std::fs::write(dir.join("rules/a.conf.example"), "SecNope\n").unwrap();
    std::fs::create_dir_all(dir.join("rules/dir.conf")).unwrap();
    std::fs::write(dir.join("tail.conf"), "SecMarker END\n").unwrap();
    let mut set = Ruleset::new();
    set.add_file(dir.join("main.conf")).unwrap();
    let ids: Vec<_> = set.rules().filter_map(Rule::id).collect();
    assert_eq!(ids, [1, 2]);
    assert!(set.directives()[1].location.origin.ends_with("a.conf"));
    assert!(matches!(set.directives()[3].kind, DirectiveKind::Marker(_)));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn include_errors() {
    let dir = scratch("include-errors");
    let load = |src: &str| {
        std::fs::write(dir.join("main.conf"), src).unwrap();
        let mut set = Ruleset::new();
        let e = set.add_file(dir.join("main.conf")).unwrap_err();
        assert!(set.directives().is_empty());
        e.0.into_iter()
            .map(|e| format!("{}: {}", e.location.line, e.message))
            .collect::<Vec<_>>()
    };
    let missing = load("\nInclude missing.conf\n");
    assert_eq!(missing.len(), 1);
    assert!(missing[0].starts_with("2: cannot read "), "{missing:?}");
    assert_eq!(
        load("Include none-*.conf"),
        ["1: Include \"none-*.conf\" matches no file"]
    );
    assert_eq!(
        load("Include */x.conf"),
        ["1: Include \"*/x.conf\": wildcards are allowed in the file name only"]
    );
    let nodir = load("Include nodir/*.conf");
    assert!(
        nodir[0].starts_with("1: Include \"nodir/*.conf\": cannot list "),
        "{nodir:?}"
    );
    assert_eq!(load("Include a b"), ["1: Include takes one path"]);
    assert_eq!(load("Include .."), ["1: Include \"..\" names no file"]);
    assert_eq!(load("SecNope"), ["1: unsupported directive SecNope"]);
    let deep = load("Include main.conf");
    assert_eq!(deep, ["1: Include nests more than 16 files deep"]);

    let mut set = Ruleset::new();
    let e = set.add_file(dir.join("absent.conf")).unwrap_err();
    assert_eq!(e.0[0].location.line, 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn wildcards() {
    assert!(wildcard("*.conf", "a.conf"));
    assert!(wildcard("REQUEST-9??-*.conf", "REQUEST-920-X.conf"));
    assert!(!wildcard("*.conf", "a.conf.example"));
    assert!(wildcard("*", ""));
    assert!(wildcard("a*b*c", "aXbYbZc"));
    assert!(!wildcard("a?c", "ac"));
    assert!(!wildcard("abc", "abd"));
}

#[test]
fn line_lookup() {
    let l = &logical_lines("a \\\nb \\\nc")[0];
    assert_eq!(l.text, "a b c");
    assert_eq!(l.line_at(0), 1);
    assert_eq!(l.line_at(2), 2);
    assert_eq!(l.line_at(4), 3);
    let arg = Arg {
        text: String::new(),
        offsets: Vec::new(),
    };
    assert_eq!(arg.offset(3), 0);
    let items: Vec<_> = split_at_spaces(" a  bc ").collect();
    assert_eq!(items, [(1, "a"), (4, "bc")]);
}

#[test]
fn action_names() {
    let written = [
        "id:1",
        "phase:2",
        "msg:m",
        "logdata:l",
        "tag:t",
        "ver:v",
        "rev:1",
        "severity:2",
        "maturity:1",
        "accuracy:1",
        "pass",
        "block",
        "deny",
        "drop",
        "allow",
        "redirect:/x",
        "status:403",
        "t:none",
        "setvar:tx.a=1",
        "expirevar:ip.a=1",
        "initcol:ip=x",
        "setuid:u",
        "setsid:s",
        "ctl:ruleEngine=On",
        "skip:1",
        "skipAfter:END",
        "chain",
        "capture",
        "multiMatch",
        "log",
        "nolog",
        "auditlog",
        "noauditlog",
    ];
    for w in written {
        let action = parse_action(
            w.split(':').next().unwrap(),
            w.split_once(':').map(|(_, v)| v),
        )
        .unwrap_or_else(|e| panic!("{w}: {e}"));
        assert_eq!(action.name(), w.split(':').next().unwrap(), "{w}");
    }
}
