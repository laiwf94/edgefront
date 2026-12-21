//! A parser for the subset of SecLang, ModSecurity's rule language, that the
//! OWASP Core Rule Set uses.
//!
//! [`parse`] reads one file's text into [`Directive`]s, and [`Ruleset`]
//! gathers the directives of many files, follows `Include`, and checks what
//! only the whole set can show: that rule ids are unique and that every
//! `skipAfter` names a marker or rule that comes after it.
//!
//! # What is read
//!
//! The file syntax is Apache's, as ModSecurity reads it: a line ending in a
//! backslash continues on the next, a line starting with `#` is a comment,
//! and arguments are separated by whitespace, with double or single quotes
//! around an argument that holds spaces; inside the quotes, a backslash
//! before the quote character or before another backslash stands for that
//! character, and every other backslash is kept. Directive names are case-insensitive.
//!
//! | directive | |
//! |---|---|
//! | `SecRule VARIABLES OPERATOR [ACTIONS]` | a rule; `chain` joins it to the next `SecRule` |
//! | `SecAction ACTIONS` | a rule that always matches |
//! | `SecMarker NAME` | a target for `skipAfter` |
//! | `SecDefaultAction ACTIONS` | the actions a phase's rules start from |
//! | `SecRuleRemoveById`, `ByTag`, `ByMsg` | remove rules loaded before |
//! | `SecRuleUpdateTargetById`, `ByTag`, `ByMsg` | add or exclude a rule's variables |
//! | `SecRuleUpdateActionById ID[:OFFSET] ACTIONS` | replace a rule's actions |
//! | `SecComponentSignature`, `SecRuleEngine`, body access and limits | settings |
//! | `Include PATH` | another file, with `*` and `?` in its last component ([`Ruleset::add_file`] only) |
//!
//! Audit and debug log directives (`SecAuditEngine`, `SecDebugLog` and the
//! like) are accepted and kept as [`DirectiveKind::Ignored`], since
//! edgefront logs through its own access log and telemetry. Every other
//! directive, variable, operator, transformation or action is an error
//! that names it, rather than a rule that silently does less than it says.
//!
//! Each error carries the file and the physical line it was found on: for a
//! rule written over many continued lines, the line of the action or
//! argument at fault, not only the line the rule starts on.
//!
//! # What is checked here
//!
//! Everything a rule's text alone can show: known variables, with keys only
//! on collections; known operators; actions with well-formed values (ids
//! above zero, phases 1 to 5, severities 0 to 7, statuses 100 to 599);
//! macros (`%{tx.score}`) naming known variables; `chain` followed by a
//! `SecRule`; and, as ModSecurity requires, ids, phases, metadata and
//! disruptive actions only on the rule that starts a chain. Regular
//! expressions, phrase lists and byte ranges are compiled by the engine,
//! which reports them against the rule's [`Location`].

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a directive, rule or error is: the file (or the name given to
/// [`parse`]) and the 1-based physical line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub origin: Arc<str>,
    pub line: usize,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.origin, self.line)
    }
}

/// One parse error, at the line it was found on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub location: Location,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.message)
    }
}

/// Every error found in a file or a ruleset: parsing goes on after an error
/// at the next directive, so one run reports them all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Errors(pub Vec<Error>);

impl fmt::Display for Errors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, e) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{e}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Errors {}

// ---------------------------------------------------------------------------
// Names: variables, operators and transformations.
// ---------------------------------------------------------------------------

macro_rules! names {
    ($(#[$meta:meta])* $ty:ident { $($variant:ident = $name:literal $(| $alias:literal)*),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $ty {
            $($variant),*
        }

        impl $ty {
            /// Every value, in the order they are declared.
            pub const ALL: &'static [$ty] = &[$($ty::$variant),*];

            /// The name as SecLang writes it.
            pub fn name(self) -> &'static str {
                match self {
                    $($ty::$variant => $name),*
                }
            }

            /// Looks a name up, ignoring ASCII case as ModSecurity does.
            pub fn from_name(name: &str) -> Option<$ty> {
                $(
                    if name.eq_ignore_ascii_case($name) $(|| name.eq_ignore_ascii_case($alias))* {
                        return Some($ty::$variant);
                    }
                )*
                None
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.name())
            }
        }
    };
}

names! {
    /// A variable a rule can inspect. Collections hold many values, each
    /// under a key, and can be narrowed with `:key` or `:/regex/`; the rest
    /// hold one value.
    Variable {
        Args = "ARGS",
        ArgsCombinedSize = "ARGS_COMBINED_SIZE",
        ArgsGet = "ARGS_GET",
        ArgsGetNames = "ARGS_GET_NAMES",
        ArgsNames = "ARGS_NAMES",
        ArgsPost = "ARGS_POST",
        ArgsPostNames = "ARGS_POST_NAMES",
        AuthType = "AUTH_TYPE",
        Duration = "DURATION",
        Env = "ENV",
        Files = "FILES",
        FilesCombinedSize = "FILES_COMBINED_SIZE",
        FilesNames = "FILES_NAMES",
        FilesSizes = "FILES_SIZES",
        FilesTmpContent = "FILES_TMP_CONTENT",
        FilesTmpNames = "FILES_TMPNAMES",
        FullRequest = "FULL_REQUEST",
        FullRequestLength = "FULL_REQUEST_LENGTH",
        Global = "GLOBAL",
        HighestSeverity = "HIGHEST_SEVERITY",
        InboundDataError = "INBOUND_DATA_ERROR",
        Ip = "IP",
        MatchedVar = "MATCHED_VAR",
        MatchedVarName = "MATCHED_VAR_NAME",
        MatchedVars = "MATCHED_VARS",
        MatchedVarsNames = "MATCHED_VARS_NAMES",
        MultipartBoundaryQuoted = "MULTIPART_BOUNDARY_QUOTED",
        MultipartBoundaryWhitespace = "MULTIPART_BOUNDARY_WHITESPACE",
        MultipartCrlfLfLines = "MULTIPART_CRLF_LF_LINES",
        MultipartDataAfter = "MULTIPART_DATA_AFTER",
        MultipartDataBefore = "MULTIPART_DATA_BEFORE",
        MultipartFileLimitExceeded = "MULTIPART_FILE_LIMIT_EXCEEDED",
        MultipartFilename = "MULTIPART_FILENAME",
        MultipartHeaderFolding = "MULTIPART_HEADER_FOLDING",
        MultipartInvalidHeaderFolding = "MULTIPART_INVALID_HEADER_FOLDING",
        MultipartInvalidPart = "MULTIPART_INVALID_PART",
        MultipartInvalidQuoting = "MULTIPART_INVALID_QUOTING",
        MultipartLfLine = "MULTIPART_LF_LINE",
        MultipartMissingSemicolon = "MULTIPART_MISSING_SEMICOLON",
        MultipartName = "MULTIPART_NAME",
        MultipartPartHeaders = "MULTIPART_PART_HEADERS",
        MultipartStrictError = "MULTIPART_STRICT_ERROR",
        MultipartUnmatchedBoundary = "MULTIPART_UNMATCHED_BOUNDARY",
        OutboundDataError = "OUTBOUND_DATA_ERROR",
        PathInfo = "PATH_INFO",
        QueryString = "QUERY_STRING",
        RemoteAddr = "REMOTE_ADDR",
        RemoteHost = "REMOTE_HOST",
        RemotePort = "REMOTE_PORT",
        RemoteUser = "REMOTE_USER",
        ReqbodyError = "REQBODY_ERROR",
        ReqbodyErrorMsg = "REQBODY_ERROR_MSG",
        ReqbodyProcessor = "REQBODY_PROCESSOR",
        ReqbodyProcessorError = "REQBODY_PROCESSOR_ERROR",
        RequestBasename = "REQUEST_BASENAME",
        RequestBody = "REQUEST_BODY",
        RequestBodyLength = "REQUEST_BODY_LENGTH",
        RequestCookies = "REQUEST_COOKIES",
        RequestCookiesNames = "REQUEST_COOKIES_NAMES",
        RequestFilename = "REQUEST_FILENAME",
        RequestHeaders = "REQUEST_HEADERS",
        RequestHeadersNames = "REQUEST_HEADERS_NAMES",
        RequestLine = "REQUEST_LINE",
        RequestMethod = "REQUEST_METHOD",
        RequestProtocol = "REQUEST_PROTOCOL",
        RequestUri = "REQUEST_URI",
        RequestUriRaw = "REQUEST_URI_RAW",
        Resource = "RESOURCE",
        ResponseBody = "RESPONSE_BODY",
        ResponseContentLength = "RESPONSE_CONTENT_LENGTH",
        ResponseContentType = "RESPONSE_CONTENT_TYPE",
        ResponseHeaders = "RESPONSE_HEADERS",
        ResponseHeadersNames = "RESPONSE_HEADERS_NAMES",
        ResponseProtocol = "RESPONSE_PROTOCOL",
        ResponseStatus = "RESPONSE_STATUS",
        Rule = "RULE",
        ServerAddr = "SERVER_ADDR",
        ServerName = "SERVER_NAME",
        ServerPort = "SERVER_PORT",
        Session = "SESSION",
        SessionId = "SESSIONID",
        StatusLine = "STATUS_LINE",
        Time = "TIME",
        TimeDay = "TIME_DAY",
        TimeEpoch = "TIME_EPOCH",
        TimeHour = "TIME_HOUR",
        TimeMin = "TIME_MIN",
        TimeMon = "TIME_MON",
        TimeSec = "TIME_SEC",
        TimeWday = "TIME_WDAY",
        TimeYear = "TIME_YEAR",
        Tx = "TX",
        UniqueId = "UNIQUE_ID",
        UrlencodedError = "URLENCODED_ERROR",
        User = "USER",
        UserId = "USERID",
        Xml = "XML",
    }
}

impl Variable {
    /// Whether the variable holds many keyed values, so a target can narrow
    /// it with a key or a regex and `&` counts its members.
    pub fn is_collection(self) -> bool {
        use Variable::*;
        matches!(
            self,
            Args | ArgsGet
                | ArgsGetNames
                | ArgsNames
                | ArgsPost
                | ArgsPostNames
                | Env
                | Files
                | FilesNames
                | FilesSizes
                | FilesTmpContent
                | FilesTmpNames
                | Global
                | Ip
                | MatchedVars
                | MatchedVarsNames
                | MultipartFilename
                | MultipartName
                | MultipartPartHeaders
                | RequestCookies
                | RequestCookiesNames
                | RequestHeaders
                | RequestHeadersNames
                | Resource
                | ResponseHeaders
                | ResponseHeadersNames
                | Rule
                | Session
                | Tx
                | User
                | Xml
        )
    }

    /// Whether `setvar`, `expirevar` and `initcol` can write the
    /// collection: the transaction's own (`TX`) and the persistent ones.
    pub fn is_writable(self) -> bool {
        use Variable::*;
        matches!(self, Tx | Ip | Global | Session | User | Resource)
    }
}

names! {
    /// An operator: how a rule tests each variable's value.
    OperatorKind {
        BeginsWith = "beginsWith",
        Contains = "contains",
        ContainsWord = "containsWord",
        DetectSqli = "detectSQLi",
        DetectXss = "detectXSS",
        EndsWith = "endsWith",
        Eq = "eq",
        Ge = "ge",
        Gt = "gt",
        IpMatch = "ipMatch",
        IpMatchFromFile = "ipMatchFromFile" | "ipMatchF",
        Le = "le",
        Lt = "lt",
        NoMatch = "noMatch",
        Pm = "pm",
        PmFromFile = "pmFromFile" | "pmf",
        Rx = "rx",
        RxGlobal = "rxGlobal",
        StrEq = "streq",
        StrMatch = "strmatch",
        UnconditionalMatch = "unconditionalMatch",
        ValidateByteRange = "validateByteRange",
        ValidateUrlEncoding = "validateUrlEncoding",
        ValidateUtf8Encoding = "validateUtf8Encoding",
        Within = "within",
    }
}

impl OperatorKind {
    /// Whether the operator's argument expands macros. Regular expressions,
    /// phrase lists, address lists and byte ranges are taken literally, so a
    /// `%{` in a pattern stays a pattern.
    pub fn expands_macros(self) -> bool {
        use OperatorKind::*;
        matches!(
            self,
            BeginsWith
                | Contains
                | ContainsWord
                | EndsWith
                | Eq
                | Ge
                | Gt
                | Le
                | Lt
                | StrEq
                | Within
        )
    }

    /// Whether the operator takes no argument.
    pub fn takes_no_argument(self) -> bool {
        use OperatorKind::*;
        matches!(
            self,
            DetectSqli
                | DetectXss
                | NoMatch
                | UnconditionalMatch
                | ValidateUrlEncoding
                | ValidateUtf8Encoding
        )
    }
}

names! {
    /// A transformation applied to each value before the operator sees it.
    Transform {
        Base64Decode = "base64Decode",
        Base64DecodeExt = "base64DecodeExt",
        Base64Encode = "base64Encode",
        CmdLine = "cmdLine",
        CompressWhitespace = "compressWhitespace",
        CssDecode = "cssDecode",
        EscapeSeqDecode = "escapeSeqDecode",
        HexDecode = "hexDecode",
        HexEncode = "hexEncode",
        HtmlEntityDecode = "htmlEntityDecode",
        JsDecode = "jsDecode",
        Length = "length",
        Lowercase = "lowercase",
        Md5 = "md5",
        None = "none",
        NormalizePath = "normalizePath" | "normalisePath",
        NormalizePathWin = "normalizePathWin" | "normalisePathWin",
        RemoveComments = "removeComments",
        RemoveCommentsChar = "removeCommentsChar",
        RemoveNulls = "removeNulls",
        RemoveWhitespace = "removeWhitespace",
        ReplaceComments = "replaceComments",
        ReplaceNulls = "replaceNulls",
        Sha1 = "sha1",
        SqlHexDecode = "sqlHexDecode",
        Trim = "trim",
        TrimLeft = "trimLeft",
        TrimRight = "trimRight",
        Uppercase = "uppercase",
        UrlDecode = "urlDecode",
        UrlDecodeUni = "urlDecodeUni",
        UrlEncode = "urlEncode",
        Utf8ToUnicode = "utf8toUnicode",
    }
}

// ---------------------------------------------------------------------------
// The parsed forms.
// ---------------------------------------------------------------------------

/// A string that may hold macros, such as `%{tx.critical_anomaly_score}`,
/// which the engine expands when the rule runs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MacroString {
    pub parts: Vec<MacroPart>,
}

/// A piece of a [`MacroString`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroPart {
    Literal(String),
    /// `%{VARIABLE}` or `%{VARIABLE.key}`, with the key lowercased for
    /// collections whose keys ModSecurity compares without case.
    Var {
        variable: Variable,
        key: Option<String>,
    },
}

impl MacroString {
    /// A string with no macros.
    pub fn literal(s: &str) -> MacroString {
        if s.is_empty() {
            MacroString::default()
        } else {
            MacroString {
                parts: vec![MacroPart::Literal(s.to_owned())],
            }
        }
    }

    /// The text if it holds no macros.
    pub fn as_literal(&self) -> Option<&str> {
        match self.parts.as_slice() {
            [] => Some(""),
            [MacroPart::Literal(s)] => Some(s),
            _ => None,
        }
    }

    /// Whether it holds at least one macro.
    pub fn has_macros(&self) -> bool {
        self.parts
            .iter()
            .any(|p| matches!(p, MacroPart::Var { .. }))
    }
}

impl fmt::Display for MacroString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for part in &self.parts {
            match part {
                MacroPart::Literal(s) => f.write_str(s)?,
                MacroPart::Var {
                    variable,
                    key: None,
                } => write!(f, "%{{{variable}}}")?,
                MacroPart::Var {
                    variable,
                    key: Some(k),
                } => write!(f, "%{{{variable}.{k}}}")?,
            }
        }
        Ok(())
    }
}

/// How a target narrows a collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    /// `ARGS:name`: the member with this key (compared without case).
    Key(String),
    /// `ARGS:/^id_/`: the members whose keys match the regex.
    Regex(String),
}

/// One entry of a rule's variable list, such as `ARGS`, `!ARGS:foo`,
/// `&TX:score` or `REQUEST_COOKIES:/__utm/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub variable: Variable,
    pub selector: Option<Selector>,
    /// `!`: remove the matching members from the list instead of adding.
    pub exclude: bool,
    /// `&`: inspect the number of members rather than their values.
    pub count: bool,
}

/// A rule's operator, such as `@rx ^foo` or `!@within %{tx.allowed}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operator {
    pub kind: OperatorKind,
    /// `!`: the rule matches when the operator does not.
    pub negated: bool,
    /// The argument; a single literal unless the operator expands macros.
    pub argument: MacroString,
}

/// A phase a rule runs in: 1 request headers, 2 request body, 3 response
/// headers, 4 response body, 5 logging.
pub type Phase = u8;

/// A range of rule ids, inclusive; a single id is a range of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdRange {
    pub start: u64,
    pub end: u64,
}

impl IdRange {
    pub fn contains(&self, id: u64) -> bool {
        (self.start..=self.end).contains(&id)
    }
}

/// The rule engine's mode, for `SecRuleEngine` and `ctl:ruleEngine`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineMode {
    On,
    Off,
    /// Rules run and log but do not disrupt.
    DetectionOnly,
}

/// The request body parser, for `ctl:requestBodyProcessor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyProcessor {
    UrlEncoded,
    Multipart,
    Xml,
    Json,
}

/// What a body over its limit does, for `SecRequestBodyLimitAction` and
/// `SecResponseBodyLimitAction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitAction {
    Reject,
    ProcessPartial,
}

/// How far `allow` reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllowScope {
    /// `allow`: skip every remaining rule of the transaction.
    All,
    /// `allow:phase`: skip the rest of this phase.
    Phase,
    /// `allow:request`: skip the remaining request phases.
    Request,
}

/// What a matching rule does to the transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Disruptive {
    Pass,
    /// Whatever `SecDefaultAction` says for the phase; with CRS's anomaly
    /// scoring, a pass that only adds to the score.
    Block,
    Deny,
    Drop,
    Allow(AllowScope),
    Redirect(MacroString),
}

/// What `setvar` does to the variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetVarOp {
    /// `tx.name=value`, or `tx.name` alone for `1`.
    Set(MacroString),
    /// `tx.name=+value`.
    Add(MacroString),
    /// `tx.name=-value`.
    Sub(MacroString),
    /// `!tx.name`.
    Delete,
}

/// A `setvar` action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetVar {
    pub collection: Variable,
    pub name: MacroString,
    pub op: SetVarOp,
}

/// A `ctl` action: a change to the engine for this transaction only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ctl {
    /// Accepted for compatibility; edgefront has no audit log of its own.
    AuditEngine(String),
    /// Accepted for compatibility; edgefront has no audit log of its own.
    AuditLogParts(String),
    ForceRequestBodyVariable(bool),
    RequestBodyAccess(bool),
    RequestBodyLimit(u64),
    RequestBodyProcessor(BodyProcessor),
    RuleEngine(EngineMode),
    RuleRemoveById(IdRange),
    RuleRemoveByMsg(String),
    RuleRemoveByTag(String),
    RuleRemoveTargetById(IdRange, Target),
    RuleRemoveTargetByMsg(String, Target),
    RuleRemoveTargetByTag(String, Target),
}

/// One action of a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Id(u64),
    Phase(Phase),
    Msg(MacroString),
    LogData(MacroString),
    Tag(MacroString),
    Ver(String),
    Rev(String),
    Severity(u8),
    Maturity(u8),
    Accuracy(u8),
    Disruptive(Disruptive),
    Status(u16),
    /// `t:name`; `t:none` clears the transformations before it, including
    /// those from `SecDefaultAction`.
    Transform(Transform),
    SetVar(SetVar),
    ExpireVar {
        collection: Variable,
        name: MacroString,
        seconds: MacroString,
    },
    InitCol {
        collection: Variable,
        key: MacroString,
    },
    SetUid(MacroString),
    SetSid(MacroString),
    Ctl(Ctl),
    Skip(u32),
    SkipAfter(String),
    Chain,
    Capture,
    MultiMatch,
    Log,
    NoLog,
    AuditLog,
    NoAuditLog,
}

impl Action {
    /// Whether ModSecurity allows the action only on the rule that starts a
    /// chain: ids, phases, metadata, flow and disruptive actions.
    fn starter_only(&self) -> bool {
        matches!(
            self,
            Action::Id(_)
                | Action::Phase(_)
                | Action::Msg(_)
                | Action::LogData(_)
                | Action::Tag(_)
                | Action::Ver(_)
                | Action::Rev(_)
                | Action::Severity(_)
                | Action::Maturity(_)
                | Action::Accuracy(_)
                | Action::Disruptive(_)
                | Action::Status(_)
                | Action::Skip(_)
                | Action::SkipAfter(_)
        )
    }

    fn name(&self) -> &'static str {
        match self {
            Action::Id(_) => "id",
            Action::Phase(_) => "phase",
            Action::Msg(_) => "msg",
            Action::LogData(_) => "logdata",
            Action::Tag(_) => "tag",
            Action::Ver(_) => "ver",
            Action::Rev(_) => "rev",
            Action::Severity(_) => "severity",
            Action::Maturity(_) => "maturity",
            Action::Accuracy(_) => "accuracy",
            Action::Disruptive(Disruptive::Pass) => "pass",
            Action::Disruptive(Disruptive::Block) => "block",
            Action::Disruptive(Disruptive::Deny) => "deny",
            Action::Disruptive(Disruptive::Drop) => "drop",
            Action::Disruptive(Disruptive::Allow(_)) => "allow",
            Action::Disruptive(Disruptive::Redirect(_)) => "redirect",
            Action::Status(_) => "status",
            Action::Transform(_) => "t",
            Action::SetVar(_) => "setvar",
            Action::ExpireVar { .. } => "expirevar",
            Action::InitCol { .. } => "initcol",
            Action::SetUid(_) => "setuid",
            Action::SetSid(_) => "setsid",
            Action::Ctl(_) => "ctl",
            Action::Skip(_) => "skip",
            Action::SkipAfter(_) => "skipAfter",
            Action::Chain => "chain",
            Action::Capture => "capture",
            Action::MultiMatch => "multiMatch",
            Action::Log => "log",
            Action::NoLog => "nolog",
            Action::AuditLog => "auditlog",
            Action::NoAuditLog => "noauditlog",
        }
    }
}

/// A `SecRule` or `SecAction`, with the rules chained to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub location: Location,
    /// The variables inspected; empty for `SecAction`.
    pub targets: Vec<Target>,
    /// `@unconditionalMatch` for `SecAction`.
    pub operator: Operator,
    pub actions: Vec<Action>,
    /// The next rule of the chain, which must also match for this rule's
    /// disruptive action to run.
    pub chained: Option<Box<Rule>>,
}

impl Rule {
    /// The rule's id; every rule that starts a chain has one.
    pub fn id(&self) -> Option<u64> {
        self.actions.iter().find_map(|a| match a {
            Action::Id(id) => Some(*id),
            _ => None,
        })
    }

    /// The phase written on the rule, if any; the engine falls back to 2,
    /// ModSecurity's default.
    pub fn phase(&self) -> Option<Phase> {
        self.actions.iter().rev().find_map(|a| match a {
            Action::Phase(p) => Some(*p),
            _ => None,
        })
    }

    /// The rule's tags, in order, as literals (tags with macros are
    /// skipped, since they cannot be matched before the rule runs).
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.actions.iter().filter_map(|a| match a {
            Action::Tag(t) => t.as_literal(),
            _ => None,
        })
    }

    /// The rule's message, if it has one.
    pub fn msg(&self) -> Option<&MacroString> {
        self.actions.iter().rev().find_map(|a| match a {
            Action::Msg(m) => Some(m),
            _ => None,
        })
    }

    /// The rules of the chain after this one.
    pub fn chain(&self) -> impl Iterator<Item = &Rule> {
        std::iter::successors(self.chained.as_deref(), |r| r.chained.as_deref())
    }
}

/// A setting directive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    RuleEngine(EngineMode),
    RequestBodyAccess(bool),
    ResponseBodyAccess(bool),
    RequestBodyLimit(u64),
    RequestBodyNoFilesLimit(u64),
    RequestBodyInMemoryLimit(u64),
    RequestBodyLimitAction(LimitAction),
    ResponseBodyLimit(u64),
    ResponseBodyLimitAction(LimitAction),
    ResponseBodyMimeType(Vec<String>),
    ArgumentSeparator(char),
    CollectionTimeout(u64),
}

/// What a directive says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectiveKind {
    Rule(Rule),
    Marker(String),
    DefaultAction(Vec<Action>),
    RemoveById(Vec<IdRange>),
    RemoveByTag(String),
    RemoveByMsg(String),
    UpdateTargetById {
        ids: Vec<IdRange>,
        targets: Vec<Target>,
        replaced: Option<Vec<Target>>,
    },
    UpdateTargetByTag {
        tag: String,
        targets: Vec<Target>,
        replaced: Option<Vec<Target>>,
    },
    UpdateTargetByMsg {
        msg: String,
        targets: Vec<Target>,
        replaced: Option<Vec<Target>>,
    },
    /// Replaces the listed kinds of action on rule `id`, or on the rule
    /// `offset` places down its chain.
    UpdateActionById {
        id: u64,
        offset: Option<u32>,
        actions: Vec<Action>,
    },
    ComponentSignature(String),
    Setting(Setting),
    /// An audit or debug log directive, accepted and not acted on; the name
    /// is as written.
    Ignored(String),
}

/// One directive and where it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    pub location: Location,
    pub kind: DirectiveKind,
}

// ---------------------------------------------------------------------------
// Lexing: logical lines and arguments.
// ---------------------------------------------------------------------------

/// Directives whose effect is on ModSecurity's own logs and files, which
/// edgefront replaces with its access log and telemetry.
const IGNORED: &[&str] = &[
    "SecAuditEngine",
    "SecAuditLog",
    "SecAuditLog2",
    "SecAuditLogDirMode",
    "SecAuditLogFileMode",
    "SecAuditLogFormat",
    "SecAuditLogParts",
    "SecAuditLogRelevantStatus",
    "SecAuditLogStorageDir",
    "SecAuditLogType",
    "SecDataDir",
    "SecDebugLog",
    "SecDebugLogLevel",
    "SecPcreMatchLimit",
    "SecPcreMatchLimitRecursion",
    "SecStatusEngine",
    "SecTmpDir",
    "SecTmpSaveUploadedFiles",
    "SecUnicodeMapFile",
    "SecUploadDir",
    "SecUploadFileMode",
    "SecUploadKeepFiles",
];

/// A directive's text with continuations joined, and the physical line each
/// part of it came from.
struct Logical {
    text: String,
    /// (offset in `text`, physical line), ascending by offset.
    lines: Vec<(usize, usize)>,
}

impl Logical {
    fn line_at(&self, offset: usize) -> usize {
        let i = self.lines.partition_point(|&(o, _)| o <= offset);
        self.lines[i.saturating_sub(1)].1
    }
}

fn logical_lines(src: &str) -> Vec<Logical> {
    let mut out = Vec::new();
    let mut current: Option<Logical> = None;
    for (i, raw) in src.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim_end();
        let (content, continues) = match trimmed.strip_suffix('\\') {
            Some(c) => (c, true),
            None => (line, false),
        };
        let logical = current.get_or_insert_with(|| Logical {
            text: String::new(),
            lines: Vec::new(),
        });
        logical.lines.push((logical.text.len(), i + 1));
        logical.text.push_str(content);
        if !continues {
            out.extend(current.take());
        }
    }
    out.extend(current);
    out
}

/// One argument, unquoted, with the offset in the logical line of each of
/// its bytes, so an error inside it can name the physical line.
struct Arg {
    text: String,
    offsets: Vec<usize>,
}

impl Arg {
    fn offset(&self, i: usize) -> usize {
        self.offsets
            .get(i)
            .or(self.offsets.last())
            .copied()
            .unwrap_or(0)
    }
}

/// Splits a logical line into arguments as Apache's `ap_getword_conf` does:
/// a quoted argument runs to the matching quote, a backslash before that
/// quote or before another backslash puts that character in the argument,
/// and other backslashes are kept. (CRS writes a literal backslash in a
/// pattern as `\x5c`, so it reads the same under either convention.)
fn split_args(text: &str) -> Result<Vec<Arg>, (usize, String)> {
    let bytes = text.as_bytes();
    let mut args = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let mut arg = Arg {
            text: String::new(),
            offsets: Vec::new(),
        };
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            let start = i;
            i += 1;
            let mut seg = i;
            loop {
                if i >= bytes.len() {
                    return Err((start, "argument has no closing quote".to_owned()));
                }
                if bytes[i] == b'\\'
                    && matches!(bytes.get(i + 1), Some(&c) if c == quote || c == b'\\')
                {
                    push_span(&mut arg, text, seg, i);
                    seg = i + 1;
                    i += 2;
                } else if bytes[i] == quote {
                    push_span(&mut arg, text, seg, i);
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            push_span(&mut arg, text, start, i);
        }
        args.push(arg);
    }
    Ok(args)
}

fn push_span(arg: &mut Arg, text: &str, from: usize, to: usize) {
    arg.text.push_str(&text[from..to]);
    arg.offsets.extend(from..to);
}

// ---------------------------------------------------------------------------
// Parsing.
// ---------------------------------------------------------------------------

/// Parses one file's text. `origin` names it in locations and errors.
/// `Include` is an error here, since there is no directory to resolve it
/// against; [`Ruleset::add_file`] follows it.
pub fn parse(src: &str, origin: &str) -> Result<Vec<Directive>, Errors> {
    let origin: Arc<str> = Arc::from(origin);
    let mut directives = Vec::new();
    let mut errors = Vec::new();
    for item in parse_items(src, &origin) {
        match item {
            Ok(Item::Directive(d)) => directives.push(d),
            Ok(Item::Include(_, location)) => errors.push(Error {
                location,
                message: "Include needs a file to resolve against; load it with Ruleset::add_file"
                    .to_owned(),
            }),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(directives)
    } else {
        Err(Errors(errors))
    }
}

enum Item {
    Directive(Directive),
    Include(String, Location),
}

/// The parser's state for one logical line: where errors go.
struct Ctx<'a> {
    origin: &'a Arc<str>,
    logical: &'a Logical,
}

impl Ctx<'_> {
    fn location(&self, offset: usize) -> Location {
        Location {
            origin: self.origin.clone(),
            line: self.logical.line_at(offset),
        }
    }

    fn error(&self, offset: usize, message: impl Into<String>) -> Error {
        Error {
            location: self.location(offset),
            message: message.into(),
        }
    }

    /// An error at byte `i` of `arg`.
    fn at(&self, arg: &Arg, i: usize, message: impl Into<String>) -> Error {
        self.error(arg.offset(i), message)
    }
}

fn parse_items(src: &str, origin: &Arc<str>) -> Vec<Result<Item, Error>> {
    let mut out: Vec<Result<Item, Error>> = Vec::new();
    // The rules of a chain still open, outermost first, with the logical
    // line each started on for the error if the chain never closes.
    let mut chain: Vec<Rule> = Vec::new();
    // Set while skipping the chained rules of a starter that was rejected,
    // so they are not reported again as rules without ids.
    let mut orphaned = false;
    let logicals = logical_lines(src);
    for logical in &logicals {
        let trimmed = logical.text.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let ctx = Ctx { origin, logical };
        let args = match split_args(&logical.text) {
            Ok(args) => args,
            Err((offset, message)) => {
                out.push(Err(ctx.error(offset, message)));
                continue;
            }
        };
        let (name, rest) = args
            .split_first()
            .expect("a non-blank line has an argument");
        let location = ctx.location(name.offset(0));
        let lower = name.text.to_ascii_lowercase();

        if orphaned {
            if lower == "secrule" {
                orphaned = rest.last().is_some_and(|a| {
                    split_actions(&a.text)
                        .is_ok_and(|p| p.iter().any(|(_, x)| x.eq_ignore_ascii_case("chain")))
                });
                continue;
            }
            orphaned = false;
        }
        if !chain.is_empty() && lower != "secrule" && lower != "secaction" {
            let open = close_chain(&mut chain);
            out.push(Err(Error {
                location: open.location.clone(),
                message: format!(
                    "rule {} ends with chain but the next directive is {}, not SecRule",
                    describe(&open),
                    name.text
                ),
            }));
        }

        let result = match lower.as_str() {
            "secrule" | "secaction" => {
                match parse_rule(&ctx, name, rest, location.clone(), !chain.is_empty()) {
                    Ok(rule) => {
                        let continues = rule.actions.contains(&Action::Chain);
                        chain.push(rule);
                        if continues {
                            continue;
                        }
                        let rule = close_chain(&mut chain);
                        out.push(Ok(Item::Directive(Directive {
                            location: rule.location.clone(),
                            kind: DirectiveKind::Rule(rule),
                        })));
                        continue;
                    }
                    Err((e, opens_chain)) => {
                        // Drop any chain this rule was part of, and skip the
                        // rest of a chain it starts: its starter is wrong.
                        chain.clear();
                        orphaned = opens_chain;
                        Err(e)
                    }
                }
            }
            "include" => match rest {
                [path] => {
                    out.push(Ok(Item::Include(path.text.clone(), location)));
                    continue;
                }
                _ => Err(ctx.at(name, 0, "Include takes one path")),
            },
            _ => parse_directive(&ctx, name, rest, &lower),
        };
        match result {
            Ok(kind) => out.push(Ok(Item::Directive(Directive { location, kind }))),
            Err(e) => out.push(Err(e)),
        }
    }
    if !chain.is_empty() {
        let open = close_chain(&mut chain);
        out.push(Err(Error {
            location: open.location.clone(),
            message: format!(
                "rule {} ends with chain but the file ends before the next SecRule",
                describe(&open)
            ),
        }));
    }
    out
}

fn describe(rule: &Rule) -> String {
    match rule.id() {
        Some(id) => format!("id {id}"),
        None => format!("at line {}", rule.location.line),
    }
}

/// Nests the open chain's rules into its starter.
fn close_chain(chain: &mut Vec<Rule>) -> Rule {
    let mut next: Option<Box<Rule>> = None;
    while let Some(mut rule) = chain.pop() {
        rule.chained = next;
        next = Some(Box::new(rule));
    }
    *next.expect("close_chain is called on an open chain")
}

fn parse_rule(
    ctx: &Ctx<'_>,
    name: &Arg,
    rest: &[Arg],
    location: Location,
    chained: bool,
) -> Result<Rule, (Error, bool)> {
    let syntax = |e: Error| (e, false);
    let is_action = name.text.eq_ignore_ascii_case("SecAction");
    let (targets, operator, actions) = if is_action {
        let [actions] = rest else {
            return Err(syntax(ctx.at(
                name,
                0,
                "SecAction takes one argument: its actions",
            )));
        };
        let operator = Operator {
            kind: OperatorKind::UnconditionalMatch,
            negated: false,
            argument: MacroString::default(),
        };
        (
            Vec::new(),
            operator,
            parse_actions(ctx, actions).map_err(syntax)?,
        )
    } else {
        let (vars, op, actions) = match rest {
            [vars, op] => (vars, op, None),
            [vars, op, actions] => (vars, op, Some(actions)),
            _ => {
                return Err(syntax(ctx.at(
                    name,
                    0,
                    "SecRule takes two or three arguments: variables, operator and actions",
                )));
            }
        };
        let targets = parse_targets(ctx, vars).map_err(syntax)?;
        if targets.iter().all(|t| t.exclude) {
            return Err(syntax(ctx.at(vars, 0, "the variable list only excludes")));
        }
        let operator = parse_operator(ctx, op).map_err(syntax)?;
        let actions = match actions {
            Some(a) => parse_actions(ctx, a).map_err(syntax)?,
            None => Vec::new(),
        };
        (targets, operator, actions)
    };

    if chained {
        if let Some(a) = actions.iter().find(|a| a.starter_only()) {
            return Err(syntax(Error {
                location,
                message: format!("{} can only be on the rule that starts a chain", a.name()),
            }));
        }
        if is_action {
            return Err(syntax(Error {
                location,
                message: "a chain continues with SecRule, not SecAction".to_owned(),
            }));
        }
    } else {
        let opens_chain = actions.contains(&Action::Chain);
        let message = match actions
            .iter()
            .filter(|a| matches!(a, Action::Id(_)))
            .count()
        {
            0 => Some("rule has no id"),
            1 => None,
            _ => Some("rule has more than one id"),
        };
        if let Some(message) = message {
            let message = message.to_owned();
            return Err((Error { location, message }, opens_chain));
        }
    }
    Ok(Rule {
        location,
        targets,
        operator,
        actions,
        chained: None,
    })
}

fn parse_directive(
    ctx: &Ctx<'_>,
    name: &Arg,
    rest: &[Arg],
    lower: &str,
) -> Result<DirectiveKind, Error> {
    let one = |what: &str| -> Result<&Arg, Error> {
        match rest {
            [a] => Ok(a),
            _ => Err(ctx.at(name, 0, format!("{} takes one argument: {what}", name.text))),
        }
    };
    let kind = match lower {
        "secmarker" => {
            let marker = one("the marker's name")?;
            if marker.text.is_empty() {
                return Err(ctx.at(marker, 0, "marker name is empty"));
            }
            DirectiveKind::Marker(marker.text.clone())
        }
        "secdefaultaction" => {
            let arg = one("its actions")?;
            let actions = parse_actions(ctx, arg)?;
            for a in &actions {
                if matches!(
                    a,
                    Action::Id(_) | Action::Chain | Action::Skip(_) | Action::SkipAfter(_)
                ) {
                    return Err(ctx.at(
                        arg,
                        0,
                        format!("{} is not allowed in SecDefaultAction", a.name()),
                    ));
                }
            }
            if !actions.iter().any(|a| matches!(a, Action::Phase(_))) {
                return Err(ctx.at(arg, 0, "SecDefaultAction needs a phase"));
            }
            if !actions.iter().any(|a| matches!(a, Action::Disruptive(_))) {
                return Err(ctx.at(arg, 0, "SecDefaultAction needs a disruptive action"));
            }
            DirectiveKind::DefaultAction(actions)
        }
        "secruleremovebyid" => {
            if rest.is_empty() {
                return Err(ctx.at(name, 0, "SecRuleRemoveById takes one or more ids or ranges"));
            }
            let mut ids = Vec::new();
            for arg in rest {
                for (i, part) in split_at_spaces(&arg.text) {
                    ids.push(parse_id_range(part).map_err(|m| ctx.at(arg, i, m))?);
                }
            }
            DirectiveKind::RemoveById(ids)
        }
        "secruleremovebytag" => DirectiveKind::RemoveByTag(one("a tag")?.text.clone()),
        "secruleremovebymsg" => DirectiveKind::RemoveByMsg(one("a message")?.text.clone()),
        "secruleupdatetargetbyid" | "secruleupdatetargetbytag" | "secruleupdatetargetbymsg" => {
            let (key, targets, replaced) = match rest {
                [key, targets] => (key, targets, None),
                [key, targets, replaced] => (key, targets, Some(replaced)),
                _ => {
                    return Err(ctx.at(
                        name,
                        0,
                        format!(
                            "{} takes two or three arguments: the rules, the variables and what they replace",
                            name.text
                        ),
                    ));
                }
            };
            let targets = parse_targets(ctx, targets)?;
            let replaced = replaced.map(|r| parse_targets(ctx, r)).transpose()?;
            match lower {
                "secruleupdatetargetbyid" => {
                    let mut ids = Vec::new();
                    for (i, part) in split_at_spaces(&key.text) {
                        ids.push(parse_id_range(part).map_err(|m| ctx.at(key, i, m))?);
                    }
                    if ids.is_empty() {
                        return Err(ctx.at(key, 0, "no rule id"));
                    }
                    DirectiveKind::UpdateTargetById {
                        ids,
                        targets,
                        replaced,
                    }
                }
                "secruleupdatetargetbytag" => DirectiveKind::UpdateTargetByTag {
                    tag: key.text.clone(),
                    targets,
                    replaced,
                },
                _ => DirectiveKind::UpdateTargetByMsg {
                    msg: key.text.clone(),
                    targets,
                    replaced,
                },
            }
        }
        "secruleupdateactionbyid" => {
            let [key, arg] = rest else {
                return Err(ctx.at(
                    name,
                    0,
                    "SecRuleUpdateActionById takes two arguments: the rule id and its actions",
                ));
            };
            let (id, offset) = match key.text.split_once(':') {
                Some((id, offset)) => {
                    let offset = offset
                        .parse::<u32>()
                        .map_err(|_| ctx.at(key, id.len() + 1, "chain offset is not a number"))?;
                    (id, Some(offset))
                }
                None => (key.text.as_str(), None),
            };
            let id = parse_id(id).map_err(|m| ctx.at(key, 0, m))?;
            let actions = parse_actions(ctx, arg)?;
            if let Some(a) = actions
                .iter()
                .find(|a| matches!(a, Action::Id(_) | Action::Phase(_)))
            {
                return Err(ctx.at(
                    arg,
                    0,
                    format!(
                        "SecRuleUpdateActionById cannot change a rule's {}",
                        a.name()
                    ),
                ));
            }
            DirectiveKind::UpdateActionById {
                id,
                offset,
                actions,
            }
        }
        "seccomponentsignature" => {
            DirectiveKind::ComponentSignature(one("the component's name")?.text.clone())
        }
        "secruleengine" => {
            let arg = one("On, Off or DetectionOnly")?;
            DirectiveKind::Setting(Setting::RuleEngine(
                parse_engine_mode(&arg.text).map_err(|m| ctx.at(arg, 0, m))?,
            ))
        }
        "secrequestbodyaccess" | "secresponsebodyaccess" => {
            let arg = one("On or Off")?;
            let on = parse_on_off(&arg.text).map_err(|m| ctx.at(arg, 0, m))?;
            DirectiveKind::Setting(if lower == "secrequestbodyaccess" {
                Setting::RequestBodyAccess(on)
            } else {
                Setting::ResponseBodyAccess(on)
            })
        }
        "secrequestbodylimit"
        | "secrequestbodynofileslimit"
        | "secrequestbodyinmemorylimit"
        | "secresponsebodylimit"
        | "seccollectiontimeout" => {
            let arg = one("a number")?;
            let n = arg
                .text
                .parse::<u64>()
                .map_err(|_| ctx.at(arg, 0, format!("{:?} is not a number", arg.text)))?;
            DirectiveKind::Setting(match lower {
                "secrequestbodylimit" => Setting::RequestBodyLimit(n),
                "secrequestbodynofileslimit" => Setting::RequestBodyNoFilesLimit(n),
                "secrequestbodyinmemorylimit" => Setting::RequestBodyInMemoryLimit(n),
                "secresponsebodylimit" => Setting::ResponseBodyLimit(n),
                _ => Setting::CollectionTimeout(n),
            })
        }
        "secrequestbodylimitaction" | "secresponsebodylimitaction" => {
            let arg = one("Reject or ProcessPartial")?;
            let action = if arg.text.eq_ignore_ascii_case("Reject") {
                LimitAction::Reject
            } else if arg.text.eq_ignore_ascii_case("ProcessPartial") {
                LimitAction::ProcessPartial
            } else {
                return Err(ctx.at(
                    arg,
                    0,
                    format!("{:?} is not Reject or ProcessPartial", arg.text),
                ));
            };
            DirectiveKind::Setting(if lower == "secrequestbodylimitaction" {
                Setting::RequestBodyLimitAction(action)
            } else {
                Setting::ResponseBodyLimitAction(action)
            })
        }
        "secresponsebodymimetype" => {
            if rest.is_empty() {
                return Err(ctx.at(name, 0, "SecResponseBodyMimeType takes one or more types"));
            }
            let types = rest
                .iter()
                .flat_map(|a| a.text.split_ascii_whitespace())
                .map(str::to_ascii_lowercase)
                .collect();
            DirectiveKind::Setting(Setting::ResponseBodyMimeType(types))
        }
        "secargumentseparator" => {
            let arg = one("one character")?;
            let mut chars = arg.text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => DirectiveKind::Setting(Setting::ArgumentSeparator(c)),
                _ => return Err(ctx.at(arg, 0, "the argument separator is one character")),
            }
        }
        _ => match IGNORED.iter().find(|n| n.eq_ignore_ascii_case(lower)) {
            Some(_) => DirectiveKind::Ignored(name.text.clone()),
            None => {
                return Err(ctx.at(name, 0, format!("unsupported directive {}", name.text)));
            }
        },
    };
    Ok(kind)
}

/// Pieces of `s` between ASCII whitespace, with each one's byte offset.
fn split_at_spaces(s: &str) -> impl Iterator<Item = (usize, &str)> {
    s.split(|c: char| c.is_ascii_whitespace())
        .scan(0, |pos, part| {
            let start = *pos;
            *pos += part.len() + 1;
            Some((start, part))
        })
        .filter(|(_, part)| !part.is_empty())
}

fn parse_id(s: &str) -> Result<u64, String> {
    match s.parse::<u64>() {
        Ok(0) => Err("rule id 0 is not allowed".to_owned()),
        Ok(id) => Ok(id),
        Err(_) => Err(format!("{s:?} is not a rule id")),
    }
}

fn parse_id_range(s: &str) -> Result<IdRange, String> {
    match s.split_once('-') {
        Some((a, b)) => {
            let (start, end) = (parse_id(a)?, parse_id(b)?);
            if start > end {
                return Err(format!("id range {s} runs backwards"));
            }
            Ok(IdRange { start, end })
        }
        None => {
            let id = parse_id(s)?;
            Ok(IdRange { start: id, end: id })
        }
    }
}

fn parse_on_off(s: &str) -> Result<bool, String> {
    if s.eq_ignore_ascii_case("On") {
        Ok(true)
    } else if s.eq_ignore_ascii_case("Off") {
        Ok(false)
    } else {
        Err(format!("{s:?} is not On or Off"))
    }
}

fn parse_engine_mode(s: &str) -> Result<EngineMode, String> {
    if s.eq_ignore_ascii_case("On") {
        Ok(EngineMode::On)
    } else if s.eq_ignore_ascii_case("Off") {
        Ok(EngineMode::Off)
    } else if s.eq_ignore_ascii_case("DetectionOnly") {
        Ok(EngineMode::DetectionOnly)
    } else {
        Err(format!("{s:?} is not On, Off or DetectionOnly"))
    }
}

// Targets.

fn parse_targets(ctx: &Ctx<'_>, arg: &Arg) -> Result<Vec<Target>, Error> {
    let mut targets = Vec::new();
    let mut start = 0;
    for piece in split_targets(&arg.text) {
        let target = parse_target(piece).map_err(|(i, m)| ctx.at(arg, start + i, m))?;
        targets.push(target);
        start += piece.len() + 1;
    }
    Ok(targets)
}

/// Splits a variable list at `|`, except inside a `/regex/` selector, where
/// `|` is alternation.
fn split_targets(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'|' => {
                pieces.push(&s[start..i]);
                start = i + 1;
            }
            b':' if bytes.get(i + 1) == Some(&b'/') => {
                // A regex selector runs to the next unescaped slash.
                let mut j = i + 2;
                while j < bytes.len() && bytes[j] != b'/' {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    pieces.push(&s[start..]);
    pieces
}

/// Parses one target; errors carry their byte offset within `s`.
fn parse_target(s: &str) -> Result<Target, (usize, String)> {
    let trimmed = s.trim_start();
    let lead = s.len() - trimmed.len();
    let s = trimmed.trim_end();
    let (exclude, count, body, prefix) = match s.as_bytes().first() {
        Some(b'!') => (true, false, &s[1..], 1),
        Some(b'&') => (false, true, &s[1..], 1),
        _ => (false, false, s, 0),
    };
    if body.is_empty() {
        return Err((lead, "empty variable".to_owned()));
    }
    let (name, selector) = match body.split_once(':') {
        Some((name, sel)) => (name, Some(sel)),
        None => (body, None),
    };
    let variable = Variable::from_name(name)
        .ok_or_else(|| (lead + prefix, format!("unsupported variable {name}")))?;
    let at_selector = lead + prefix + name.len() + 1;
    let selector = match selector {
        None => None,
        Some(sel) => {
            if !variable.is_collection() {
                return Err((
                    at_selector,
                    format!("{variable} holds one value and takes no key"),
                ));
            }
            let sel = strip_quotes(sel);
            if sel.is_empty() {
                return Err((at_selector, format!("empty key on {variable}")));
            }
            if sel.len() >= 2 && sel.starts_with('/') && sel.ends_with('/') {
                Some(Selector::Regex(sel[1..sel.len() - 1].to_owned()))
            } else {
                Some(Selector::Key(sel.to_owned()))
            }
        }
    };
    if exclude && selector.is_none() {
        return Err((lead, format!("!{variable} excludes nothing: name a key")));
    }
    if count && !variable.is_collection() {
        return Err((
            lead,
            format!("&{variable} counts a variable that holds one value"),
        ));
    }
    Ok(Target {
        variable,
        selector,
        exclude,
        count,
    })
}

fn strip_quotes(s: &str) -> &str {
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

// Operators.

fn parse_operator(ctx: &Ctx<'_>, arg: &Arg) -> Result<Operator, Error> {
    let s = arg.text.as_str();
    let (negated, rest, at) = match s.strip_prefix('!') {
        Some(r) => (true, r, 1),
        None => (false, s, 0),
    };
    let Some(named) = rest.strip_prefix('@') else {
        // No operator name: a regular expression, as ModSecurity reads it.
        return Ok(Operator {
            kind: OperatorKind::Rx,
            negated,
            argument: MacroString::literal(rest),
        });
    };
    let name_len = named
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(named.len());
    let name = &named[..name_len];
    let kind = OperatorKind::from_name(name)
        .ok_or_else(|| ctx.at(arg, at, format!("unsupported operator @{name}")))?;
    let argument = named[name_len..].trim_start();
    let at_arg = s.len() - argument.len();
    if kind.takes_no_argument() {
        if !argument.is_empty() {
            return Err(ctx.at(arg, at_arg, format!("@{kind} takes no argument")));
        }
    } else if argument.is_empty() {
        return Err(ctx.at(arg, at, format!("@{kind} needs an argument")));
    }
    let argument = if kind.expands_macros() {
        parse_macros(argument).map_err(|(i, m)| ctx.at(arg, at_arg + i, m))?
    } else {
        MacroString::literal(argument)
    };
    Ok(Operator {
        kind,
        negated,
        argument,
    })
}

// Macros.

/// Parses `%{VAR}` and `%{VAR.key}` macros; errors carry their byte offset.
fn parse_macros(s: &str) -> Result<MacroString, (usize, String)> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut rest = s;
    let mut base = 0;
    while let Some(i) = rest.find("%{") {
        literal.push_str(&rest[..i]);
        let inner_start = i + 2;
        let Some(len) = rest[inner_start..].find('}') else {
            return Err((base + i, "macro %{ has no closing }".to_owned()));
        };
        let inner = &rest[inner_start..inner_start + len];
        let (name, key) = match inner.split_once('.') {
            Some((n, k)) => (n, Some(k)),
            None => (inner, None),
        };
        let variable = Variable::from_name(name)
            .ok_or_else(|| (base + i, format!("macro names unknown variable {name:?}")))?;
        let key = match key {
            Some(_) if !variable.is_collection() => {
                return Err((
                    base + i,
                    format!("macro %{{{inner}}}: {variable} holds one value and takes no key"),
                ));
            }
            Some("") => return Err((base + i, format!("macro %{{{inner}}} has an empty key"))),
            Some(k) => Some(k.to_ascii_lowercase()),
            None => None,
        };
        if !literal.is_empty() {
            parts.push(MacroPart::Literal(std::mem::take(&mut literal)));
        }
        parts.push(MacroPart::Var { variable, key });
        let consumed = inner_start + len + 1;
        base += consumed;
        rest = &rest[consumed..];
    }
    literal.push_str(rest);
    if !literal.is_empty() {
        parts.push(MacroPart::Literal(literal));
    }
    Ok(MacroString { parts })
}

// Actions.

/// Splits an action list at commas outside single quotes. Each piece is
/// (byte offset in the argument, text).
fn split_actions(s: &str) -> Result<Vec<(usize, &str)>, (usize, String)> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut quoted: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quoted.is_some() => i += 1,
            b'\'' => {
                quoted = match quoted {
                    Some(_) => None,
                    None => Some(i),
                }
            }
            b',' if quoted.is_none() => {
                out.push((start, &s[start..i]));
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(q) = quoted {
        return Err((q, "quoted action value has no closing quote".to_owned()));
    }
    out.push((start, &s[start..]));
    Ok(out
        .into_iter()
        .filter_map(|(at, piece)| {
            let trimmed = piece.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some((at + (piece.len() - piece.trim_start().len()), trimmed))
            }
        })
        .collect())
}

/// The value of a `name:value` action: single quotes removed, with `\'`
/// and `\\` inside them unescaped as ModSecurity does.
fn unquote_value(v: &str) -> Result<String, String> {
    let Some(inner) = v.strip_prefix('\'') else {
        return Ok(v.to_owned());
    };
    let Some(inner) = inner.strip_suffix('\'') else {
        return Err("quoted action value has text after its closing quote".to_owned());
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(n @ ('\'' | '\\')) => out.push(n),
                other => {
                    out.push('\\');
                    out.extend(other);
                }
            }
        } else if c == '\'' {
            return Err("quoted action value has text after its closing quote".to_owned());
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn parse_actions(ctx: &Ctx<'_>, arg: &Arg) -> Result<Vec<Action>, Error> {
    let pieces = split_actions(&arg.text).map_err(|(i, m)| ctx.at(arg, i, m))?;
    let mut actions = Vec::with_capacity(pieces.len());
    for (at, piece) in pieces {
        let (name, value) = match piece.split_once(':') {
            Some((n, v)) => (n.trim(), Some(v.trim())),
            None => (piece, None),
        };
        let value = value
            .map(unquote_value)
            .transpose()
            .map_err(|m| ctx.at(arg, at, format!("{name}: {m}")))?;
        let action = parse_action(name, value.as_deref()).map_err(|m| ctx.at(arg, at, m))?;
        actions.push(action);
    }
    Ok(actions)
}

fn parse_action(name: &str, value: Option<&str>) -> Result<Action, String> {
    let lower = name.to_ascii_lowercase();
    let need = |v: Option<&str>| -> Result<String, String> {
        match v {
            Some(v) => Ok(v.to_owned()),
            None => Err(format!("{name} needs a value")),
        }
    };
    let none = |action: Action| -> Result<Action, String> {
        match value {
            None => Ok(action),
            Some(_) => Err(format!("{name} takes no value")),
        }
    };
    let macros = |v: &str| -> Result<MacroString, String> {
        parse_macros(v).map_err(|(_, m)| format!("{name}: {m}"))
    };
    Ok(match lower.as_str() {
        "id" => Action::Id(parse_id(&need(value)?)?),
        "phase" => Action::Phase(parse_phase(&need(value)?)?),
        "msg" => Action::Msg(macros(&need(value)?)?),
        "logdata" => Action::LogData(macros(&need(value)?)?),
        "tag" => Action::Tag(macros(&need(value)?)?),
        "ver" => Action::Ver(need(value)?),
        "rev" => Action::Rev(need(value)?),
        "severity" => Action::Severity(parse_severity(&need(value)?)?),
        "maturity" | "accuracy" => {
            let v = need(value)?;
            let n = match v.parse::<u8>() {
                Ok(n @ 1..=9) => n,
                _ => return Err(format!("{name} is 1 to 9, not {v:?}")),
            };
            if lower == "maturity" {
                Action::Maturity(n)
            } else {
                Action::Accuracy(n)
            }
        }
        "pass" => none(Action::Disruptive(Disruptive::Pass))?,
        "block" => none(Action::Disruptive(Disruptive::Block))?,
        "deny" => none(Action::Disruptive(Disruptive::Deny))?,
        "drop" => none(Action::Disruptive(Disruptive::Drop))?,
        "allow" => Action::Disruptive(Disruptive::Allow(match value {
            None => AllowScope::All,
            Some(v) if v.eq_ignore_ascii_case("phase") => AllowScope::Phase,
            Some(v) if v.eq_ignore_ascii_case("request") => AllowScope::Request,
            Some(v) => return Err(format!("allow takes phase or request, not {v:?}")),
        })),
        "redirect" => Action::Disruptive(Disruptive::Redirect(macros(&need(value)?)?)),
        "status" => {
            let v = need(value)?;
            match v.parse::<u16>() {
                Ok(s @ 100..=599) => Action::Status(s),
                _ => return Err(format!("status {v:?} is not an HTTP status")),
            }
        }
        "t" => {
            let v = need(value)?;
            Action::Transform(
                Transform::from_name(&v)
                    .ok_or_else(|| format!("unsupported transformation {v}"))?,
            )
        }
        "setvar" => Action::SetVar(parse_setvar(&need(value)?)?),
        "expirevar" => {
            let v = need(value)?;
            let Some((var, seconds)) = v.split_once('=') else {
                return Err(format!("expirevar {v:?} has no =seconds"));
            };
            let (collection, name) = parse_collection_var(var)?;
            Action::ExpireVar {
                collection,
                name,
                seconds: macros(seconds)?,
            }
        }
        "initcol" => {
            let v = need(value)?;
            let Some((coll, key)) = v.split_once('=') else {
                return Err(format!("initcol {v:?} has no =key"));
            };
            let collection = writable_collection(coll)?;
            if collection == Variable::Tx {
                return Err("initcol cannot open TX, which every transaction has".to_owned());
            }
            Action::InitCol {
                collection,
                key: macros(key)?,
            }
        }
        "setuid" => Action::SetUid(macros(&need(value)?)?),
        "setsid" => Action::SetSid(macros(&need(value)?)?),
        "ctl" => Action::Ctl(parse_ctl(&need(value)?)?),
        "skip" => {
            let v = need(value)?;
            match v.parse::<u32>() {
                Ok(n) if n > 0 => Action::Skip(n),
                _ => return Err(format!("skip {v:?} is not a positive number")),
            }
        }
        "skipafter" => {
            let v = need(value)?;
            if v.is_empty() {
                return Err("skipAfter needs a marker".to_owned());
            }
            Action::SkipAfter(v)
        }
        "chain" => none(Action::Chain)?,
        "capture" => none(Action::Capture)?,
        "multimatch" => none(Action::MultiMatch)?,
        "log" => none(Action::Log)?,
        "nolog" => none(Action::NoLog)?,
        "auditlog" => none(Action::AuditLog)?,
        "noauditlog" => none(Action::NoAuditLog)?,
        _ => return Err(format!("unsupported action {name}")),
    })
}

fn parse_phase(v: &str) -> Result<Phase, String> {
    match v.to_ascii_lowercase().as_str() {
        "request" => Ok(2),
        "response" => Ok(4),
        "logging" => Ok(5),
        other => match other.parse::<u8>() {
            Ok(p @ 1..=5) => Ok(p),
            _ => Err(format!(
                "phase is 1 to 5, request, response or logging, not {v:?}"
            )),
        },
    }
}

const SEVERITIES: [&str; 8] = [
    "EMERGENCY",
    "ALERT",
    "CRITICAL",
    "ERROR",
    "WARNING",
    "NOTICE",
    "INFO",
    "DEBUG",
];

fn parse_severity(v: &str) -> Result<u8, String> {
    if let Some(i) = SEVERITIES.iter().position(|s| s.eq_ignore_ascii_case(v)) {
        return Ok(i as u8);
    }
    match v.parse::<u8>() {
        Ok(n @ 0..=7) => Ok(n),
        _ => Err(format!(
            "severity is 0 to 7 or a name like CRITICAL, not {v:?}"
        )),
    }
}

fn writable_collection(name: &str) -> Result<Variable, String> {
    match Variable::from_name(name) {
        Some(v) if v.is_writable() => Ok(v),
        _ => Err(format!(
            "{name:?} is not a collection rules can write (TX, IP, GLOBAL, SESSION, USER, RESOURCE)"
        )),
    }
}

/// `tx.name`, with macros allowed in the name.
fn parse_collection_var(s: &str) -> Result<(Variable, MacroString), String> {
    let Some((coll, name)) = s.split_once('.') else {
        return Err(format!("{s:?} is not collection.name"));
    };
    let collection = writable_collection(coll)?;
    if name.is_empty() {
        return Err(format!("{s:?} has an empty name"));
    }
    let name = parse_macros(name).map_err(|(_, m)| m)?;
    Ok((collection, name))
}

fn parse_setvar(v: &str) -> Result<SetVar, String> {
    if let Some(var) = v.strip_prefix('!') {
        let (collection, name) = parse_collection_var(var)?;
        return Ok(SetVar {
            collection,
            name,
            op: SetVarOp::Delete,
        });
    }
    let (var, op) = match v.split_once('=') {
        None => (v, SetVarOp::Set(MacroString::literal("1"))),
        Some((var, value)) => {
            let parse = |s: &str| parse_macros(s).map_err(|(_, m)| format!("setvar: {m}"));
            let op = if let Some(n) = value.strip_prefix('+') {
                SetVarOp::Add(parse(n)?)
            } else if let Some(n) = value.strip_prefix('-') {
                SetVarOp::Sub(parse(n)?)
            } else {
                SetVarOp::Set(parse(value)?)
            };
            (var, op)
        }
    };
    let (collection, name) = parse_collection_var(var)?;
    Ok(SetVar {
        collection,
        name,
        op,
    })
}

fn parse_ctl(v: &str) -> Result<Ctl, String> {
    let Some((name, value)) = v.split_once('=') else {
        return Err(format!("ctl {v:?} has no =value"));
    };
    let target_of = |value: &str| -> Result<(String, Target), String> {
        let Some((key, target)) = value.split_once(';') else {
            return Err(format!("ctl:{name} {value:?} has no ;VARIABLE"));
        };
        let target = parse_target(target).map_err(|(_, m)| m)?;
        if target.exclude || target.count {
            return Err(format!("ctl:{name} names a variable without ! or &"));
        }
        Ok((key.to_owned(), target))
    };
    Ok(match name.to_ascii_lowercase().as_str() {
        "auditengine" => Ctl::AuditEngine(value.to_owned()),
        "auditlogparts" => Ctl::AuditLogParts(value.to_owned()),
        "forcerequestbodyvariable" => Ctl::ForceRequestBodyVariable(parse_on_off(value)?),
        "requestbodyaccess" => Ctl::RequestBodyAccess(parse_on_off(value)?),
        "requestbodylimit" => Ctl::RequestBodyLimit(
            value
                .parse()
                .map_err(|_| format!("ctl:requestBodyLimit {value:?} is not a number"))?,
        ),
        "requestbodyprocessor" => {
            Ctl::RequestBodyProcessor(match value.to_ascii_uppercase().as_str() {
                "URLENCODED" => BodyProcessor::UrlEncoded,
                "MULTIPART" => BodyProcessor::Multipart,
                "XML" => BodyProcessor::Xml,
                "JSON" => BodyProcessor::Json,
                _ => return Err(format!("unsupported request body processor {value}")),
            })
        }
        "ruleengine" => Ctl::RuleEngine(parse_engine_mode(value)?),
        "ruleremovebyid" => Ctl::RuleRemoveById(parse_id_range(value)?),
        "ruleremovebymsg" => Ctl::RuleRemoveByMsg(value.to_owned()),
        "ruleremovebytag" => Ctl::RuleRemoveByTag(value.to_owned()),
        "ruleremovetargetbyid" => {
            let (id, target) = target_of(value)?;
            Ctl::RuleRemoveTargetById(parse_id_range(&id)?, target)
        }
        "ruleremovetargetbymsg" => {
            let (msg, target) = target_of(value)?;
            Ctl::RuleRemoveTargetByMsg(msg, target)
        }
        "ruleremovetargetbytag" => {
            let (tag, target) = target_of(value)?;
            Ctl::RuleRemoveTargetByTag(tag, target)
        }
        _ => return Err(format!("unsupported ctl {name}")),
    })
}

// ---------------------------------------------------------------------------
// Rulesets: many files, Include, and checks across them.
// ---------------------------------------------------------------------------

/// How deep `Include` may nest, which also stops a file that includes
/// itself.
const MAX_INCLUDE_DEPTH: usize = 16;

/// The directives of many files in load order, with the checks only the
/// whole set allows.
#[derive(Debug, Default)]
pub struct Ruleset {
    directives: Vec<Directive>,
    ids: HashMap<u64, Location>,
}

impl Ruleset {
    pub fn new() -> Ruleset {
        Ruleset::default()
    }

    /// The directives loaded so far, in order.
    pub fn directives(&self) -> &[Directive] {
        &self.directives
    }

    /// The rules loaded so far, in order.
    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.directives.iter().filter_map(|d| match &d.kind {
            DirectiveKind::Rule(r) => Some(r),
            _ => None,
        })
    }

    /// Adds one file's text, named `origin`. Nothing is added unless the
    /// whole text parses and none of its ids is already taken.
    pub fn add_str(&mut self, src: &str, origin: &str) -> Result<(), Errors> {
        let directives = parse(src, origin)?;
        self.extend(directives)
    }

    /// Adds a file, following its `Include` directives relative to the
    /// directory of the file they are in. Nothing is added unless every
    /// file parses.
    pub fn add_file(&mut self, path: impl AsRef<Path>) -> Result<(), Errors> {
        let mut directives = Vec::new();
        let mut errors = Vec::new();
        load_file(path.as_ref(), None, 0, &mut directives, &mut errors);
        if errors.is_empty() {
            self.extend(directives)
        } else {
            Err(Errors(errors))
        }
    }

    fn extend(&mut self, directives: Vec<Directive>) -> Result<(), Errors> {
        let mut errors = Vec::new();
        let mut seen: HashMap<u64, Location> = HashMap::new();
        for d in &directives {
            if let DirectiveKind::Rule(rule) = &d.kind {
                let id = rule.id().expect("parse gives every chain starter an id");
                if let Some(first) = self.ids.get(&id).or_else(|| seen.get(&id)) {
                    errors.push(Error {
                        location: rule.location.clone(),
                        message: format!("rule id {id} is already used at {first}"),
                    });
                } else {
                    seen.insert(id, rule.location.clone());
                }
            }
        }
        if !errors.is_empty() {
            return Err(Errors(errors));
        }
        self.ids.extend(seen);
        self.directives.extend(directives);
        Ok(())
    }

    /// Checks what can only be known once every file is in: each
    /// `skipAfter` names a `SecMarker` or rule id that comes after the rule.
    pub fn check(&self) -> Result<(), Errors> {
        // The last position of each marker and rule id: a skip is good if
        // its target appears anywhere after it.
        let mut last: HashMap<&str, usize> = HashMap::new();
        let ids: Vec<(usize, String)> = self
            .directives
            .iter()
            .enumerate()
            .filter_map(|(i, d)| match &d.kind {
                DirectiveKind::Rule(r) => r.id().map(|id| (i, id.to_string())),
                _ => None,
            })
            .collect();
        for (i, d) in self.directives.iter().enumerate() {
            if let DirectiveKind::Marker(m) = &d.kind {
                last.insert(m, i);
            }
        }
        for (i, id) in &ids {
            last.insert(id, *i);
        }
        let mut errors = Vec::new();
        for (i, d) in self.directives.iter().enumerate() {
            let DirectiveKind::Rule(rule) = &d.kind else {
                continue;
            };
            for a in &rule.actions {
                if let Action::SkipAfter(target) = a
                    && last.get(target.as_str()).is_none_or(|&at| at <= i)
                {
                    errors.push(Error {
                        location: rule.location.clone(),
                        message: format!(
                            "skipAfter:{target} names no SecMarker or rule after this rule"
                        ),
                    });
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Errors(errors))
        }
    }
}

fn load_file(
    path: &Path,
    from: Option<&Location>,
    depth: usize,
    directives: &mut Vec<Directive>,
    errors: &mut Vec<Error>,
) {
    let origin = path.display().to_string();
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            errors.push(Error {
                location: from.cloned().unwrap_or(Location {
                    origin: Arc::from(origin.as_str()),
                    line: 0,
                }),
                message: format!("cannot read {origin}: {e}"),
            });
            return;
        }
    };
    let origin: Arc<str> = Arc::from(origin);
    let dir = path.parent().unwrap_or(Path::new("."));
    for item in parse_items(&src, &origin) {
        match item {
            Ok(Item::Directive(d)) => directives.push(d),
            Ok(Item::Include(pattern, location)) => {
                if depth + 1 >= MAX_INCLUDE_DEPTH {
                    errors.push(Error {
                        location,
                        message: format!("Include nests more than {MAX_INCLUDE_DEPTH} files deep"),
                    });
                    continue;
                }
                match expand_include(dir, &pattern) {
                    Ok(paths) => {
                        for p in paths {
                            load_file(&p, Some(&location), depth + 1, directives, errors);
                        }
                    }
                    Err(message) => errors.push(Error { location, message }),
                }
            }
            Err(e) => errors.push(e),
        }
    }
}

/// The files an `Include` names, sorted: one path, or a pattern with `*`
/// and `?` in its last component. A pattern that matches nothing is an
/// error, as a missing file is.
fn expand_include(dir: &Path, pattern: &str) -> Result<Vec<PathBuf>, String> {
    let path = dir.join(pattern);
    let parent = path.parent().unwrap_or(Path::new("."));
    if parent.to_string_lossy().contains(['*', '?']) {
        return Err(format!(
            "Include {pattern:?}: wildcards are allowed in the file name only"
        ));
    }
    let file = path
        .file_name()
        .and_then(|f| f.to_str())
        .ok_or_else(|| format!("Include {pattern:?} names no file"))?;
    if !file.contains(['*', '?']) {
        return Ok(vec![path]);
    }
    let entries = std::fs::read_dir(parent)
        .map_err(|e| format!("Include {pattern:?}: cannot list {}: {e}", parent.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| e.file_name().to_str().is_some_and(|n| wildcard(file, n)))
        .map(|e| e.path())
        .collect();
    if paths.is_empty() {
        return Err(format!("Include {pattern:?} matches no file"));
    }
    paths.sort();
    Ok(paths)
}

/// Matches `name` against a pattern where `*` is any run of characters and
/// `?` is one character.
fn wildcard(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if let Some((sp, sn)) = star {
            pi = sp + 1;
            ni = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests;
