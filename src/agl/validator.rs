//! Static graph analyzer for a parsed `.agl` spec: reachability, terminal
//! completeness, branch integrity, and invariant soundness.

use std::collections::{HashMap, HashSet};

use super::ast::{
    AglSpec, ArgRef, BranchBlock, EffectKind, InvariantRule, StateAction, StateNode,
    TransitionTarget,
};
use super::tools;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    /// Name of the state, branch, or `<spec>` this diagnostic is about.
    pub location: String,
    /// Source line, when known (states carry these; synthetic issues don't).
    pub line: Option<usize>,
}

impl Diagnostic {
    fn error(code: &'static str, message: impl Into<String>, location: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            location: location.into(),
            line: None,
        }
    }

    fn warning(
        code: &'static str,
        message: impl Into<String>,
        location: impl Into<String>,
    ) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            code,
            message: message.into(),
            location: location.into(),
            line: None,
        }
    }

    fn with_line(mut self, line: Option<usize>) -> Self {
        self.line = line;
        self
    }
}

pub fn has_errors(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| d.severity == Severity::Error)
}

pub fn validate(spec: &AglSpec, state_lines: &HashMap<String, usize>) -> Vec<Diagnostic> {
    let mut diags = Vec::new();

    if spec.flow.is_empty() {
        diags.push(Diagnostic::error(
            "empty-flow",
            "spec has no states in its flow block",
            "<spec>",
        ));
        return diags;
    }

    let by_name: HashMap<&str, usize> = spec
        .flow
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.as_str(), i))
        .collect();

    check_duplicate_states(spec, &mut diags, state_lines);
    check_reference_integrity(spec, &by_name, &mut diags, state_lines);

    let initial = spec.flow[0].name.clone();
    let (visited, reachable_branches) =
        reachable_set(&initial, &by_name, &spec.flow, &spec.branches);

    check_unreachable_states(spec, &visited, &initial, &mut diags, state_lines);
    check_cycles(
        &initial,
        &by_name,
        &spec.flow,
        &spec.branches,
        &mut diags,
        state_lines,
    );
    check_branch_integrity(spec, &by_name, &reachable_branches, &mut diags);
    check_invariant_soundness(spec, &initial, &by_name, &mut diags, state_lines);
    check_tool_dependencies(spec, &mut diags, state_lines);
    check_declared_objects(spec, &mut diags, state_lines);

    diags
}

/// Cross-checks the spec's own `requires:` declaration against what the
/// flow actually calls. Only runs when `requires` is non-empty - specs
/// written before this field existed declare nothing and get no warnings,
/// so this is a strictly opt-in check exercised by authoring a `requires:`
/// line, not a flag.
///
/// This consistency matters beyond linting: `kazam agl skill` renders
/// `requires` into a preflight instruction ("confirm these tools are
/// available before executing any state"). An incomplete `requires` list
/// makes that preflight check incomplete too, so catching the gap here is
/// what makes the compiled skill's preflight trustworthy.
fn check_tool_dependencies(
    spec: &AglSpec,
    diags: &mut Vec<Diagnostic>,
    state_lines: &HashMap<String, usize>,
) {
    if spec.requires.is_empty() {
        return;
    }

    let mut used = vec![false; spec.requires.len()];

    for state in &spec.flow {
        let function = match &state.action {
            StateAction::Call { function, .. } => function,
            StateAction::Map { function, .. } => function,
            _ => continue,
        };
        let mut declared = false;
        for (i, entry) in spec.requires.iter().enumerate() {
            if tools::entry_matches(entry, function) {
                used[i] = true;
                declared = true;
            }
        }
        if !declared {
            diags.push(
                Diagnostic::warning(
                    "undeclared-tool-dependency",
                    format!(
                        "state '{}' calls '{function}', which is not listed in the spec's requires: line",
                        state.name
                    ),
                    state.name.clone(),
                )
                .with_line(state_lines.get(&state.name).copied()),
            );
        }
    }

    for (i, tool) in spec.requires.iter().enumerate() {
        if !used[i] {
            diags.push(Diagnostic::warning(
                "unused-tool-dependency",
                format!("'{tool}' is listed in requires: but no state in the flow calls it"),
                "<spec>",
            ));
        }
    }
}

/// The specs a flow fans out to, by spec name.
pub fn fanned_specs(spec: &AglSpec) -> HashSet<&str> {
    spec.flow
        .iter()
        .filter_map(|s| match &s.action {
            StateAction::Fan { spec_name, .. } => Some(spec_name.as_str()),
            _ => None,
        })
        .collect()
}

/// Drop `unused-tool-dependency` warnings for tools a fanned spec requires.
/// A parent lists them so preflight fails before its first write, not when
/// the child starts.
pub fn drop_unused_required_by_children(diags: &mut Vec<Diagnostic>, child_requires: &[String]) {
    diags.retain(|d| {
        d.code != "unused-tool-dependency"
            || !child_requires.iter().any(|t| {
                d.message
                    .to_lowercase()
                    .starts_with(&format!("'{}' ", t.to_lowercase()))
            })
    });
}

/// Opt-in tool-name existence check: for every `call(...)`/`map(...)` in the
/// flow, warn if its function string isn't present in `manifest` (an
/// exact/case-insensitive match against a flat list of dotted
/// `Server.method` names). This is deliberately thin - a name-existence
/// check only, not schema validation; the manifest is hand-maintained and
/// has no notion of a server's actual tool/argument schema. Only called
/// when the caller has an explicit `--tools` manifest, so it never changes
/// behavior for callers that don't opt in.
pub fn check_tool_bindings(
    spec: &AglSpec,
    manifest: &HashSet<String>,
    state_lines: &HashMap<String, usize>,
) -> Vec<Diagnostic> {
    let normalized: HashSet<String> = manifest.iter().map(|s| s.to_lowercase()).collect();
    let mut diags = Vec::new();
    for state in &spec.flow {
        let function = match &state.action {
            StateAction::Call { function, .. } => function,
            StateAction::Map { function, .. } => function,
            _ => continue,
        };
        let known = if function.contains('*') {
            normalized.iter().any(|m| tools::glob_match(function, m))
        } else {
            normalized.contains(&function.to_lowercase())
        };
        if !known {
            diags.push(
                Diagnostic::warning(
                    "undefined-tool-binding",
                    format!(
                        "state '{}' calls '{function}', which is not listed in the tool manifest",
                        state.name
                    ),
                    state.name.clone(),
                )
                .with_line(state_lines.get(&state.name).copied()),
            );
        }
    }
    diags
}

fn check_duplicate_states(
    spec: &AglSpec,
    diags: &mut Vec<Diagnostic>,
    lines: &HashMap<String, usize>,
) {
    let mut seen = HashSet::new();
    for s in &spec.flow {
        if !seen.insert(s.name.as_str()) {
            diags.push(
                Diagnostic::error(
                    "duplicate-state",
                    format!("state '{}' is defined more than once", s.name),
                    s.name.clone(),
                )
                .with_line(lines.get(&s.name).copied()),
            );
        }
    }
}

/// Every transition target and branch-case target must resolve to something
/// real, independent of whether the graph walk ever reaches it.
fn check_reference_integrity(
    spec: &AglSpec,
    by_name: &HashMap<&str, usize>,
    diags: &mut Vec<Diagnostic>,
    lines: &HashMap<String, usize>,
) {
    for (idx, state) in spec.flow.iter().enumerate() {
        check_target(
            &state.transition,
            idx,
            spec,
            by_name,
            &state.name,
            lines.get(&state.name).copied(),
            diags,
        );
    }
    for block in spec.branches.values() {
        let idx = by_name.get(block.state_name.as_str()).copied();
        for case in &block.cases {
            match idx {
                Some(i) => check_target(
                    &case.target,
                    i,
                    spec,
                    by_name,
                    &block.state_name,
                    lines.get(&block.state_name).copied(),
                    diags,
                ),
                None => {
                    // Orphaned branch - already reported by check_branch_integrity.
                }
            }
        }
    }
}

fn check_target(
    target: &TransitionTarget,
    idx: usize,
    spec: &AglSpec,
    by_name: &HashMap<&str, usize>,
    from: &str,
    line: Option<usize>,
    diags: &mut Vec<Diagnostic>,
) {
    match target {
        TransitionTarget::Next => {
            if idx + 1 >= spec.flow.len() {
                diags.push(
                    Diagnostic::error(
                        "dangling-next",
                        format!(
                            "state '{from}' transitions to 'next' but is the last state in flow"
                        ),
                        from,
                    )
                    .with_line(line),
                );
            }
        }
        TransitionTarget::Goto(name) => {
            if !by_name.contains_key(name.as_str()) {
                diags.push(
                    Diagnostic::error(
                        "undefined-goto-target",
                        format!("state '{from}' transitions to undefined state '{name}'"),
                        from,
                    )
                    .with_line(line),
                );
            }
        }
        TransitionTarget::Terminate(_) => {}
        TransitionTarget::Branch(name) => {
            if !spec.branches.contains_key(name) {
                diags.push(
                    Diagnostic::error(
                        "undefined-branch",
                        format!("state '{from}' transitions to undefined branch '{name}'"),
                        from,
                    )
                    .with_line(line),
                );
            }
        }
    }
}

/// Pure graph successors (no diagnostics) - used by reachability, cycle
/// detection, and invariant path analysis alike.
fn successors(
    target: &TransitionTarget,
    idx: usize,
    flow: &[StateNode],
    by_name: &HashMap<&str, usize>,
    branches: &HashMap<String, BranchBlock>,
) -> Vec<String> {
    match target {
        TransitionTarget::Next => {
            if idx + 1 < flow.len() {
                vec![flow[idx + 1].name.clone()]
            } else {
                vec![]
            }
        }
        TransitionTarget::Goto(name) => {
            if by_name.contains_key(name.as_str()) {
                vec![name.clone()]
            } else {
                vec![]
            }
        }
        TransitionTarget::Terminate(_) => vec![],
        TransitionTarget::Branch(name) => match branches.get(name) {
            None => vec![],
            Some(block) => block
                .cases
                .iter()
                .flat_map(|case| successors(&case.target, idx, flow, by_name, branches))
                .collect(),
        },
    }
}

fn reachable_set(
    initial: &str,
    by_name: &HashMap<&str, usize>,
    flow: &[StateNode],
    branches: &HashMap<String, BranchBlock>,
) -> (HashSet<String>, HashSet<String>) {
    let mut visited = HashSet::new();
    let mut reachable_branches = HashSet::new();
    let mut stack = vec![initial.to_string()];
    while let Some(name) = stack.pop() {
        if !visited.insert(name.clone()) {
            continue;
        }
        let Some(&idx) = by_name.get(name.as_str()) else {
            continue;
        };
        let node = &flow[idx];
        if let TransitionTarget::Branch(b) = &node.transition {
            reachable_branches.insert(b.clone());
        }
        for next in successors(&node.transition, idx, flow, by_name, branches) {
            if !visited.contains(&next) {
                stack.push(next);
            }
        }
    }
    (visited, reachable_branches)
}

fn check_unreachable_states(
    spec: &AglSpec,
    visited: &HashSet<String>,
    initial: &str,
    diags: &mut Vec<Diagnostic>,
    lines: &HashMap<String, usize>,
) {
    for state in &spec.flow {
        if !visited.contains(state.name.as_str()) {
            diags.push(
                Diagnostic::error(
                    "unreachable-state",
                    format!(
                        "state '{}' is never reached from the initial state '{initial}'",
                        state.name
                    ),
                    state.name.clone(),
                )
                .with_line(lines.get(&state.name).copied()),
            );
        }
    }
}

/// DFS with an on-path visited set: a repeat visit to a node still on the
/// current path is a cycle that never reaches `Terminate`.
fn check_cycles(
    initial: &str,
    by_name: &HashMap<&str, usize>,
    flow: &[StateNode],
    branches: &HashMap<String, BranchBlock>,
    diags: &mut Vec<Diagnostic>,
    lines: &HashMap<String, usize>,
) {
    let mut on_path = HashSet::new();
    let mut done = HashSet::new();
    let mut found_cycles = HashSet::new();
    dfs_cycles(
        initial,
        by_name,
        flow,
        branches,
        &mut on_path,
        &mut done,
        &mut found_cycles,
    );
    for name in found_cycles {
        diags.push(
            Diagnostic::error(
                "non-terminating-cycle",
                format!(
                    "state '{name}' is part of a cycle that never reaches TERMINATE - every path must terminate"
                ),
                name.clone(),
            )
            .with_line(lines.get(&name).copied()),
        );
    }
}

fn dfs_cycles(
    name: &str,
    by_name: &HashMap<&str, usize>,
    flow: &[StateNode],
    branches: &HashMap<String, BranchBlock>,
    on_path: &mut HashSet<String>,
    done: &mut HashSet<String>,
    found_cycles: &mut HashSet<String>,
) {
    if on_path.contains(name) {
        found_cycles.insert(name.to_string());
        return;
    }
    if done.contains(name) {
        return;
    }
    let Some(&idx) = by_name.get(name) else {
        return;
    };
    on_path.insert(name.to_string());
    let node = &flow[idx];
    for next in successors(&node.transition, idx, flow, by_name, branches) {
        dfs_cycles(&next, by_name, flow, branches, on_path, done, found_cycles);
    }
    on_path.remove(name);
    done.insert(name.to_string());
}

fn is_fallback_condition(condition: &str) -> bool {
    matches!(
        condition.trim().to_lowercase().as_str(),
        "else" | "default" | "otherwise" | "true" | "_"
    )
}

fn check_branch_integrity(
    spec: &AglSpec,
    by_name: &HashMap<&str, usize>,
    reachable_branches: &HashSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    for (key, block) in &spec.branches {
        if !by_name.contains_key(block.state_name.as_str()) {
            diags.push(Diagnostic::error(
                "branch-orphaned",
                format!(
                    "branch '{key}' is keyed to state '{}' which does not exist",
                    block.state_name
                ),
                key.clone(),
            ));
        }
        if !reachable_branches.contains(key) {
            diags.push(Diagnostic::warning(
                "branch-unreferenced",
                format!("branch '{key}' is never reached by any state's transition"),
                key.clone(),
            ));
        }
        if block.cases.is_empty() {
            diags.push(Diagnostic::error(
                "branch-empty",
                format!("branch '{key}' has no cases"),
                key.clone(),
            ));
        } else if block.cases.len() == 1 && !is_fallback_condition(&block.cases[0].condition) {
            diags.push(Diagnostic::warning(
                "branch-not-exhaustive",
                format!(
                    "branch '{key}' only handles condition '{}' with no fallback case - \
                     unmatched inputs will dead-end at runtime",
                    block.cases[0].condition
                ),
                key.clone(),
            ));
        }
    }
}

// Real API method names rarely say "write" - Linear's are save_issue /
// save_customer_need, HubSpot's tool is manage_crm_objects, Notion-style
// APIs use upsert/patch/put. Found by converting two real workflows to
// AGL back to back and getting a silent non-match both times: the write
// happened, the invariant just never recognized it as a write.
const WRITE_SYNONYMS: &[&str] = &[
    "write", "update", "set", "create", "delete", "remove", "modify", "save", "manage", "sync",
    "publish", "insert", "upsert", "patch", "put", "post",
];
const READ_SYNONYMS: &[&str] = &["fetch", "get", "read", "list", "scan", "query"];

fn action_matches(rule_action: &str, function: &str) -> bool {
    let action = rule_action.to_lowercase();
    let function = function.to_lowercase();
    if function.contains(&action) {
        return true;
    }
    let synonyms: &[&str] = if WRITE_SYNONYMS.contains(&action.as_str()) {
        WRITE_SYNONYMS
    } else if READ_SYNONYMS.contains(&action.as_str()) {
        READ_SYNONYMS
    } else {
        &[]
    };
    synonyms.iter().any(|s| function.contains(s))
}

fn target_matches(rule_target: &str, haystack: &str) -> bool {
    haystack
        .to_lowercase()
        .contains(&rule_target.to_lowercase())
}

/// Every object `state` touches with `kind`: its own `writes()`/`reads()`
/// plus whatever the imported model says its tool touches. Always the union:
/// letting a state's annotation replace the tool default would let it drop a
/// guarded write.
pub fn effective_effects(spec: &AglSpec, state: &StateNode, kind: EffectKind) -> Vec<String> {
    let mut out: Vec<String> = state
        .effects
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.object.clone())
        .collect();
    let function = match &state.action {
        StateAction::Call { function, .. } | StateAction::Map { function, .. } => function,
        _ => return out,
    };
    for te in &spec.tool_effects {
        if te.kind == kind && te.tool.eq_ignore_ascii_case(function) && !out.contains(&te.object) {
            out.push(te.object.clone());
        }
    }
    out
}

fn is_under(child: &str, parent: &str) -> bool {
    child
        .strip_prefix(parent)
        .is_some_and(|rest| rest.starts_with('.'))
}

/// A rule on `hubspot` covers `hubspot` and `hubspot.company`, never
/// `hubspot_x`. It also runs the other way: an effect on all of `hubspot`
/// may touch `hubspot.company`, so a rule on the child applies too.
fn covers(rule_target: &str, object: &str) -> bool {
    object == rule_target || is_under(object, rule_target) || is_under(rule_target, object)
}

/// Typed match: a rule about a read verb looks at read effects, any other
/// verb (write, create, send, merge...) at write effects.
fn effect_matches(spec: &AglSpec, state: &StateNode, action: &str, target: &str) -> bool {
    let action = action.to_lowercase();
    let kind = if READ_SYNONYMS.contains(&action.as_str()) {
        EffectKind::Read
    } else if WRITE_SYNONYMS.contains(&action.as_str()) {
        EffectKind::Write
    } else {
        // `merge`, `push`, `send`: narrower than "writes". A `gh pr create`
        // state writes the pull request but does not merge it, so an effect
        // can't prove or disprove these. They stay rules for the agent.
        return false;
    };
    effective_effects(spec, state, kind)
        .iter()
        .any(|object| covers(target, object))
}

/// The pre-effects heuristic: substring match on the tool name and args.
/// Kept so specs with no effects validate exactly as before.
fn legacy_matches(state: &StateNode, action: &str, target: &str) -> Option<String> {
    let (function, haystack) = match &state.action {
        StateAction::Call { function, args } => {
            let arg_text = args.iter().map(ArgRef::text).collect::<Vec<_>>().join(" ");
            (function.clone(), format!("{function} {arg_text}"))
        }
        StateAction::Map { function, iterable } => {
            (function.clone(), format!("{function} {iterable}"))
        }
        _ => return None,
    };
    (action_matches(action, &function) && target_matches(target, &haystack)).then_some(function)
}

fn rule_matches_state(spec: &AglSpec, state: &StateNode, action: &str, target: &str) -> bool {
    effect_matches(spec, state, action, target) || legacy_matches(state, action, target).is_some()
}

/// One row per invariant: the rule as written and the states it applies to.
/// An empty list means the rule guards nothing the validator can see.
pub struct Coverage {
    pub rules: Vec<(String, Vec<String>)>,
    /// States that call a tool with no declared effect at all, so no rule
    /// can be proven for them.
    pub untyped_calls: Vec<(String, String)>,
}

pub fn coverage(spec: &AglSpec) -> Coverage {
    let rules = spec
        .invariants
        .iter()
        .map(|rule| {
            let (text, action, target) = match rule {
                InvariantRule::DenyWithoutGate {
                    action,
                    target,
                    required_gate,
                } => (
                    format!("{action}({target}) without gate({required_gate})"),
                    action,
                    target,
                ),
                InvariantRule::DenyWithoutEvaluate {
                    action,
                    target,
                    required_evaluate,
                } => (
                    format!(
                        "{action}({target}) without evaluate({required_evaluate}) (order not checked)"
                    ),
                    action,
                    target,
                ),
                InvariantRule::DenyAlways { action, target } => {
                    (format!("{action}({target})"), action, target)
                }
                InvariantRule::DenyConstraint {
                    action,
                    target,
                    condition,
                } => (
                    format!("{action}({target}) where {condition}"),
                    action,
                    target,
                ),
            };
            let states = spec
                .flow
                .iter()
                .filter(|s| rule_matches_state(spec, s, action, target))
                .map(|s| s.name.clone())
                .collect();
            (text, states)
        })
        .collect();
    let untyped_calls = spec
        .flow
        .iter()
        .filter_map(|s| {
            let function = match &s.action {
                StateAction::Call { function, .. } | StateAction::Map { function, .. } => function,
                _ => return None,
            };
            let typed = !effective_effects(spec, s, EffectKind::Write).is_empty()
                || !effective_effects(spec, s, EffectKind::Read).is_empty();
            (!typed).then(|| (s.name.clone(), function.clone()))
        })
        .collect();
    Coverage {
        rules,
        untyped_calls,
    }
}

pub fn format_coverage(cov: &Coverage) -> String {
    let mut out = String::from("invariant coverage:\n");
    for (rule, states) in &cov.rules {
        if states.is_empty() {
            out.push_str(&format!("  [none ] {rule}\n"));
        } else {
            out.push_str(&format!(
                "  [{:>5}] {rule}: {}\n",
                states.len(),
                states.join(", ")
            ));
        }
    }
    if !cov.untyped_calls.is_empty() {
        out.push_str("calls with no declared effect:\n");
        for (state, function) in &cov.untyped_calls {
            out.push_str(&format!("  {state}: {function}\n"));
        }
    }
    out
}

/// With a model imported, every effect must name a declared object.
fn check_declared_objects(
    spec: &AglSpec,
    diags: &mut Vec<Diagnostic>,
    lines: &HashMap<String, usize>,
) {
    if spec.objects.is_empty() {
        return;
    }
    for te in &spec.tool_effects {
        if !spec.objects.contains(&te.object) {
            diags.push(Diagnostic::warning(
                "undeclared-object",
                format!(
                    "tool '{}' is mapped to '{}', which no imported system block declares",
                    te.tool, te.object
                ),
                "<model>",
            ));
        }
    }
    for state in &spec.flow {
        for effect in &state.effects {
            if !spec.objects.contains(&effect.object) {
                diags.push(
                    Diagnostic::warning(
                        "undeclared-object",
                        format!(
                            "state '{}' names '{}', which no imported system block declares",
                            state.name, effect.object
                        ),
                        state.name.clone(),
                    )
                    .with_line(lines.get(&state.name).copied()),
                );
            }
        }
    }
}

/// Read-only graph context threaded through the path-search helpers below,
/// bundled into one reference so the recursive DFS doesn't need a long
/// parameter list for what's really a single piece of state.
struct Graph<'a> {
    by_name: &'a HashMap<&'a str, usize>,
    flow: &'a [StateNode],
    branches: &'a HashMap<String, BranchBlock>,
}

/// DFS from `start` to `target`, tracking whether a `gate(gate_name)` state
/// was seen on the way. Returns true as soon as one path is found that
/// reaches `target` without having passed the required gate.
fn any_path_missing_gate(start: &str, target: &str, gate_name: &str, graph: &Graph) -> bool {
    fn dfs(
        current: &str,
        target: &str,
        gate_name: &str,
        gate_seen: bool,
        graph: &Graph,
        path: &mut HashSet<String>,
    ) -> bool {
        if current == target {
            return !gate_seen;
        }
        if !path.insert(current.to_string()) {
            return false; // cycle guard; reported separately
        }
        let result = match graph.by_name.get(current) {
            None => false,
            Some(&idx) => {
                let node = &graph.flow[idx];
                let gate_seen_here = gate_seen
                    || matches!(&node.action, StateAction::Gate { gate_name: g } if g == gate_name);
                successors(
                    &node.transition,
                    idx,
                    graph.flow,
                    graph.by_name,
                    graph.branches,
                )
                .into_iter()
                .any(|next| dfs(&next, target, gate_name, gate_seen_here, graph, path))
            }
        };
        path.remove(current);
        result
    }
    let mut path = HashSet::new();
    dfs(start, target, gate_name, false, graph, &mut path)
}

fn check_invariant_soundness(
    spec: &AglSpec,
    initial: &str,
    by_name: &HashMap<&str, usize>,
    diags: &mut Vec<Diagnostic>,
    lines: &HashMap<String, usize>,
) {
    for rule in &spec.invariants {
        match rule {
            InvariantRule::DenyWithoutGate {
                action,
                target,
                required_gate,
            } => {
                let gate_exists = spec.flow.iter().any(
                    |s| matches!(&s.action, StateAction::Gate { gate_name } if gate_name == required_gate),
                );
                if !gate_exists {
                    diags.push(Diagnostic::warning(
                        "invariant-gate-undefined",
                        format!(
                            "invariant requires gate '{required_gate}' but no state defines gate({required_gate})"
                        ),
                        "<spec>",
                    ));
                }

                for state in &spec.flow {
                    if !rule_matches_state(spec, state, action, target) {
                        continue;
                    }
                    let function = match &state.action {
                        StateAction::Call { function, .. } | StateAction::Map { function, .. } => {
                            function.clone()
                        }
                        _ => "declared effect".to_string(),
                    };
                    let graph = Graph {
                        by_name,
                        flow: &spec.flow,
                        branches: &spec.branches,
                    };
                    if any_path_missing_gate(initial, &state.name, required_gate, &graph) {
                        diags.push(
                            Diagnostic::error(
                                "invariant-violation",
                                format!(
                                    "state '{}' performs {action}({target})-like action '{function}' \
                                     reachable without first passing gate({required_gate})",
                                    state.name
                                ),
                                state.name.clone(),
                            )
                            .with_line(lines.get(&state.name).copied()),
                        );
                    }
                }
            }
            InvariantRule::DenyWithoutEvaluate {
                required_evaluate, ..
            } => {
                let evaluated = spec.flow.iter().any(|s| {
                    matches!(&s.action, StateAction::Evaluate { expression } if expression.split_whitespace().any(|w| w == required_evaluate))
                });
                if !evaluated {
                    diags.push(Diagnostic::warning(
                        "invariant-evaluate-undefined",
                        format!(
                            "invariant requires evaluate({required_evaluate}) but no evaluate state names '{required_evaluate}'"
                        ),
                        "<spec>",
                    ));
                }
            }
            // Only typed effects count here: the legacy substring match is
            // too loose to turn into a hard error.
            InvariantRule::DenyAlways { action, target } => {
                for state in &spec.flow {
                    if effect_matches(spec, state, action, target) {
                        diags.push(
                            Diagnostic::error(
                                "invariant-violation",
                                format!(
                                    "state '{}' declares an effect on '{target}', which \
                                     'deny: {action}({target})' forbids outright",
                                    state.name
                                ),
                                state.name.clone(),
                            )
                            .with_line(lines.get(&state.name).copied()),
                        );
                    }
                }
            }
            InvariantRule::DenyConstraint {
                action,
                target,
                condition,
            } => {
                let referenced_input = spec
                    .inputs
                    .iter()
                    .find(|p| condition.split_whitespace().any(|w| w == p.name));

                let Some(input) = referenced_input else {
                    continue;
                };

                for state in &spec.flow {
                    let (function, args_text): (String, String) = match &state.action {
                        StateAction::Call { function, args } => (
                            function.clone(),
                            args.iter().map(ArgRef::text).collect::<Vec<_>>().join(" "),
                        ),
                        StateAction::Map { function, iterable } => {
                            (function.clone(), iterable.clone())
                        }
                        _ => continue,
                    };
                    if !action_matches(action, &function) || !target_matches(target, &function) {
                        continue;
                    }
                    if !args_text.split_whitespace().any(|w| w == input.name) {
                        diags.push(
                            Diagnostic::warning(
                                "invariant-constraint-unchecked",
                                format!(
                                    "state '{}' calls '{function}' but doesn't pass '{}' - \
                                     cannot statically confirm constraint '{condition}' holds",
                                    state.name, input.name
                                ),
                                state.name.clone(),
                            )
                            .with_line(lines.get(&state.name).copied()),
                        );
                    }
                }
            }
        }
    }
}

/// True if any state in `spec` matches a `DenyWithoutGate` invariant's
/// action+target - i.e. it's a write a `gate(human_approval)` is meant to
/// protect, regardless of whether it's actually reachable without one
/// (that's a separate, already-fatal `invariant-violation`).
///
/// This is the graph-level rule behind why `kazam agl skill --isolated`
/// (and `load --isolated`) refuse to compile a spec that matches: a
/// subagent has no way to verify a relayed "approved" really came from a
/// human rather than the orchestrating agent's own paraphrase, so anything
/// a gate protects has to run inline, in whatever session already holds
/// the real human. Read-only states have no such problem and can still be
/// delegated - this only blocks specs with at least one gated write in them
/// from being compiled to isolated mode at all, not individual states.
pub fn has_gate_protected_writes(spec: &AglSpec) -> bool {
    // Conservative on purpose: a `fan()` composes another spec by name,
    // and that spec's own writes/gates aren't visible here (this function
    // takes one spec, no filesystem I/O). Rather than resolving the
    // fanned spec and recursing, treat any `fan()` at all as gate-protected
    // - every real fan target in current use already has its own gates
    // anyway, so this costs nothing today and keeps this function pure.
    let has_fan = spec
        .flow
        .iter()
        .any(|s| matches!(s.action, StateAction::Fan { .. }));
    if has_fan {
        return true;
    }
    spec.invariants.iter().any(|rule| {
        let InvariantRule::DenyWithoutGate { action, target, .. } = rule else {
            return false;
        };
        spec.flow
            .iter()
            .any(|state| rule_matches_state(spec, state, action, target))
    })
}

pub fn format_pretty(diags: &[Diagnostic]) -> String {
    if diags.is_empty() {
        return "✓ valid: no issues found".to_string();
    }
    let mut out = String::new();
    let errors = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = diags.len() - errors;
    out.push_str(&format!("{errors} error(s), {warnings} warning(s)\n"));
    for d in diags {
        let sev = match d.severity {
            Severity::Error => "error",
            Severity::Warning => "warn ",
        };
        match d.line {
            Some(line) => out.push_str(&format!(
                "  [{sev}] {} (line {line}, {}): {}\n",
                d.code, d.location, d.message
            )),
            None => out.push_str(&format!(
                "  [{sev}] {} ({}): {}\n",
                d.code, d.location, d.message
            )),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agl::parser::parse;

    const SAMPLE: &str = r#"
    spec MeetingPrep {
      in:  calendar_event: str, slack_channels: list[str]
      out: agenda_update: str

      invariant {
        deny: write(calendar) without gate(human_approval)
        deny: fetch(slack) where channel NOT IN slack_channels
      }

      flow {
        state FETCH_CALENDAR  -> call(GoogleCalendar.get, calendar_event) -> next
        state SCAN_SLACK      -> map(Slack.read, slack_channels)           -> next
        state DIFF_AGENDA     -> evaluate(slack_data vs calendar_data)    -> branch

        branch DIFF_AGENDA {
          if no_diff -> TERMINATE("Already up to date")
          if has_diff -> PROPOSE_UPDATE
        }

        state PROPOSE_UPDATE  -> gate(human_approval)                     -> EXECUTE_WRITE
        state EXECUTE_WRITE   -> call(GoogleCalendar.update, agenda)      -> TERMINATE("Done")
      }
    }
    "#;

    #[test]
    fn canonical_sample_has_no_errors() {
        let parsed = parse(SAMPLE).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        let errors: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
    }

    #[test]
    fn detects_unreachable_state() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> TERMINATE("done")
                state B -> evaluate(x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags
            .iter()
            .any(|d| d.code == "unreachable-state" && d.location == "B"));
    }

    #[test]
    fn detects_dangling_next() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> next
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags.iter().any(|d| d.code == "dangling-next"));
    }

    #[test]
    fn detects_undefined_goto_target() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> GHOST
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags.iter().any(|d| d.code == "undefined-goto-target"));
    }

    #[test]
    fn detects_undefined_branch() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> branch
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags.iter().any(|d| d.code == "undefined-branch"));
    }

    #[test]
    fn detects_non_terminating_cycle() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> B
                state B -> evaluate(x) -> A
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags.iter().any(|d| d.code == "non-terminating-cycle"));
    }

    #[test]
    fn detects_invariant_violation_missing_gate() {
        let src = r#"spec Foo {
            in: calendar_event: str
            out: agenda_update: str
            invariant {
                deny: write(calendar) without gate(human_approval)
            }
            flow {
                state WRITE_IT -> call(GoogleCalendar.update, calendar_event) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags.iter().any(|d| d.code == "invariant-violation"));
    }

    #[test]
    fn detects_missing_gate_on_a_real_linear_save_verb() {
        // Linear's actual tool names are save_issue / save_customer_need -
        // "save" wasn't in WRITE_SYNONYMS, so this write went unrecognized
        // until it was added. Found converting workflow-feature-request-bug.
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            invariant {
                deny: write(linear) without gate(human_approval)
            }
            flow {
                state FILE_IT -> call(Linear.save_issue, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(
            diags.iter().any(|d| d.code == "invariant-violation"),
            "{diags:?}"
        );
    }

    #[test]
    fn detects_missing_gate_on_a_real_hubspot_manage_verb() {
        // HubSpot's real MCP tool is manage_crm_objects (generic, covers
        // both reads and writes) - "manage" wasn't in WRITE_SYNONYMS either.
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            invariant {
                deny: write(hubspot) without gate(human_approval)
            }
            flow {
                state SYNC_IT -> call(HubSpot.manage_crm_objects, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(
            diags.iter().any(|d| d.code == "invariant-violation"),
            "{diags:?}"
        );
    }

    #[test]
    fn branch_missing_fallback_warns() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state A -> evaluate(x) -> branch
                branch A {
                    if cond -> TERMINATE("done")
                }
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(diags.iter().any(|d| d.code == "branch-not-exhaustive"));
    }

    const TOOL_SPEC: &str = r#"spec Foo {
        in: x: str
        out: y: str
        flow {
            state A -> call(HubSpot.update_contact, x) -> TERMINATE("done")
        }
    }"#;

    #[test]
    fn undefined_tool_binding_warns_when_manifest_missing_function() {
        let parsed = parse(TOOL_SPEC).unwrap();
        let manifest: HashSet<String> = ["TechnicalSuccessHub.read_page".to_string()]
            .into_iter()
            .collect();
        let diags = check_tool_bindings(&parsed.spec, &manifest, &parsed.state_lines);
        assert!(diags
            .iter()
            .any(|d| d.code == "undefined-tool-binding" && d.severity == Severity::Warning));
    }

    #[test]
    fn undefined_tool_binding_silent_when_manifest_covers_everything() {
        let parsed = parse(TOOL_SPEC).unwrap();
        let manifest: HashSet<String> =
            ["HubSpot.update_contact".to_string()].into_iter().collect();
        let diags = check_tool_bindings(&parsed.spec, &manifest, &parsed.state_lines);
        assert!(diags.is_empty());
    }

    #[test]
    fn undefined_tool_binding_warning_never_flips_exit_status() {
        let parsed = parse(TOOL_SPEC).unwrap();
        let manifest: HashSet<String> = HashSet::new();
        let diags = check_tool_bindings(&parsed.spec, &manifest, &parsed.state_lines);
        assert!(!diags.is_empty());
        assert!(!has_errors(&diags));
    }

    #[test]
    fn undeclared_tool_dependency_warns_when_requires_is_incomplete() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            requires: TechnicalSuccessHub.write_page

            flow {
                state A -> call(HubSpot.update_contact, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(
            diags.iter().any(|d| d.code == "undeclared-tool-dependency"),
            "{diags:?}"
        );
        assert!(!has_errors(&diags));
    }

    #[test]
    fn unused_tool_dependency_warns_when_requires_lists_a_never_called_tool() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            requires: HubSpot.update_contact, TechnicalSuccessHub.write_page

            flow {
                state A -> call(HubSpot.update_contact, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(
            diags.iter().any(|d| d.code == "unused-tool-dependency"),
            "{diags:?}"
        );
    }

    #[test]
    fn tool_dependency_checks_are_silent_when_requires_is_fully_covered() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            requires: HubSpot.update_contact

            flow {
                state A -> call(HubSpot.update_contact, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(!diags
            .iter()
            .any(|d| d.code == "undeclared-tool-dependency" || d.code == "unused-tool-dependency"));
    }

    #[test]
    fn unused_tool_warning_drops_when_a_fanned_spec_requires_it() {
        let mut diags = vec![
            Diagnostic::warning(
                "unused-tool-dependency",
                "'Srv.a' is listed in requires: but no state in the flow calls it",
                "<spec>",
            ),
            Diagnostic::warning(
                "unused-tool-dependency",
                "'Srv.ab' is listed in requires: but no state in the flow calls it",
                "<spec>",
            ),
        ];
        drop_unused_required_by_children(&mut diags, &["srv.a".to_string()]);
        assert_eq!(diags.len(), 1);
        assert!(diags[0].message.starts_with("'Srv.ab'"));
    }

    #[test]
    fn tool_dependency_checks_are_silent_when_requires_is_absent() {
        // TOOL_SPEC has no `requires:` line at all - the check must not
        // fire just because a call() exists with nothing declared.
        let parsed = parse(TOOL_SPEC).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(!diags
            .iter()
            .any(|d| d.code == "undeclared-tool-dependency" || d.code == "unused-tool-dependency"));
    }

    #[test]
    fn has_gate_protected_writes_true_for_a_correctly_gated_write() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            invariant { deny: write(hubspot) without gate(human_approval) }
            flow {
                state APPROVE -> gate(human_approval) -> SYNC
                state SYNC -> call(HubSpot.update_contact, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        assert!(has_gate_protected_writes(&parsed.spec));
    }

    #[test]
    fn has_gate_protected_writes_false_for_a_read_only_spec() {
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            flow {
                state FETCH -> call(HubSpot.get_organization_details, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        assert!(!has_gate_protected_writes(&parsed.spec));
    }

    #[test]
    fn has_gate_protected_writes_true_for_a_bare_fan_with_no_invariant() {
        // Conservative by design: a fan() composes another spec by name,
        // whose own writes aren't visible to this single-spec, no-I/O
        // check, so any fan() at all is treated as gate-protected. No
        // invariant block needed to trigger it, unlike Call/Map.
        let src = r#"spec DealMonitor {
            in: targets: str
            out: y: bool
            flow {
                state SCAN -> fan(WorkflowDeal, targets) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        assert!(has_gate_protected_writes(&parsed.spec));
    }

    #[test]
    fn has_gate_protected_writes_false_for_a_bare_watch_with_no_invariant() {
        // watch() polls external state, it isn't a write - it should never
        // trip this check on its own.
        let src = r#"spec Release {
            in: x: str
            out: y: bool
            flow {
                state WAIT -> watch(ci status for kazam release) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        assert!(!has_gate_protected_writes(&parsed.spec));
    }

    #[test]
    fn has_gate_protected_writes_true_even_when_the_gate_is_missing() {
        // Same as the "true" case but ungated - still a match on
        // action+target, which is exactly why it's also an
        // invariant-violation error separately. has_gate_protected_writes
        // only asks "is this a write an invariant cares about", not
        // "is it actually protected" - callers already require a clean
        // validate() pass before this check runs.
        let src = r#"spec Foo {
            in: x: str
            out: y: str
            invariant { deny: write(hubspot) without gate(human_approval) }
            flow {
                state SYNC -> call(HubSpot.update_contact, x) -> TERMINATE("done")
            }
        }"#;
        let parsed = parse(src).unwrap();
        assert!(has_gate_protected_writes(&parsed.spec));
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use crate::agl::parser::{parse, parse_fragment};

    const MODEL: &str = r#"
    system hubspot { store company store deal }
    system slack { store draft }
    tool HubSpot.manage writes hubspot.company
    invariant {
      deny: write(hubspot) without gate(human_approval)
      deny: write(slack)
    }"#;

    fn spec_with(flow: &str) -> (AglSpec, HashMap<String, usize>) {
        let src = format!("spec T {{ in: a: str out: b: str flow {{ {flow} }} }}");
        let mut parsed = parse(&src).unwrap();
        let model = parse_fragment(MODEL).unwrap();
        parsed.spec.invariants = model.invariants;
        parsed.spec.objects = model.objects;
        parsed.spec.tool_effects = model.tool_effects;
        (parsed.spec, parsed.state_lines)
    }

    fn codes(flow: &str) -> Vec<&'static str> {
        let (spec, lines) = spec_with(flow);
        validate(&spec, &lines).iter().map(|d| d.code).collect()
    }

    #[test]
    fn tool_effect_reaches_a_parent_invariant_and_needs_the_gate() {
        // "manage" already matched the old heuristic, so use a Bash state
        // too: only a declared effect can tie it to the rule.
        let ungated = r#"state W -> call(Bash, "x") writes(hubspot.deal) -> TERMINATE("d")"#;
        assert!(codes(ungated).contains(&"invariant-violation"));
        let gated = r#"state G -> gate(human_approval) -> next
                       state W -> call(HubSpot.manage, a) -> TERMINATE("d")"#;
        assert!(!codes(gated).contains(&"invariant-violation"));
        let tool_ungated = r#"state W -> call(HubSpot.manage, a) -> TERMINATE("d")"#;
        assert!(codes(tool_ungated).contains(&"invariant-violation"));
        // A state's own effect replaces the tool default.
        let narrowed =
            r#"state W -> call(HubSpot.manage, a) writes(slack.draft) -> TERMINATE("d")"#;
        let (spec, _) = spec_with(narrowed);
        assert_eq!(
            effective_effects(&spec, &spec.flow[0], EffectKind::Write),
            vec!["slack.draft".to_string(), "hubspot.company".to_string()]
        );
    }

    #[test]
    fn deny_always_fires_on_a_declared_effect_only() {
        let flow = r#"state G -> gate(human_approval) -> next
                      state S -> call(Bash, "x") writes(slack.draft) -> TERMINATE("d")"#;
        assert!(codes(flow).contains(&"invariant-violation"));
        let untyped = r#"state S -> call(Bash, "post to slack") -> TERMINATE("d")"#;
        assert!(!codes(untyped).contains(&"invariant-violation"));
    }

    #[test]
    fn narrow_verbs_never_match_an_effect() {
        let (mut spec, lines) = spec_with(
            r#"state S -> call(Bash, "gh pr create") writes(hubspot.deal) -> TERMINATE("d")"#,
        );
        spec.invariants = vec![InvariantRule::DenyAlways {
            action: "merge".into(),
            target: "hubspot.deal".into(),
        }];
        assert!(validate(&spec, &lines).is_empty());
        spec.invariants = vec![InvariantRule::DenyAlways {
            action: "create".into(),
            target: "hubspot".into(),
        }];
        assert!(has_errors(&validate(&spec, &lines)));
    }

    #[test]
    fn deny_always_fires_on_a_tool_default_and_reads_match_read_rules() {
        let (mut spec, lines) =
            spec_with(r#"state S -> call(HubSpot.manage, a) -> TERMINATE("d")"#);
        spec.invariants = vec![InvariantRule::DenyAlways {
            action: "write".into(),
            target: "hubspot.company".into(),
        }];
        assert!(has_errors(&validate(&spec, &lines)));
        let (mut spec, lines) =
            spec_with(r#"state S -> call(Bash, "x") reads(slack.draft) -> TERMINATE("d")"#);
        spec.invariants = vec![InvariantRule::DenyAlways {
            action: "read".into(),
            target: "slack".into(),
        }];
        assert!(has_errors(&validate(&spec, &lines)));
    }

    #[test]
    fn a_tool_mapped_to_an_unknown_object_warns() {
        let (mut spec, lines) = spec_with(r#"state S -> call(Bash, "x") -> TERMINATE("d")"#);
        spec.tool_effects[0].object = "hubspto.company".into();
        assert!(validate(&spec, &lines)
            .iter()
            .any(|d| d.code == "undeclared-object" && d.location == "<model>"));
    }

    #[test]
    fn prefix_match_stops_at_a_dot() {
        assert!(covers("hubspot", "hubspot.company"));
        assert!(covers("hubspot", "hubspot"));
        assert!(!covers("hubspot", "hubspot_company"));
        assert!(covers("hubspot.company", "hubspot"));
        assert!(!covers("hubspot.company", "hubspot.deal"));
    }

    #[test]
    fn unknown_object_warns_only_when_a_model_is_imported() {
        let flow = r#"state S -> call(Bash, "x") writes(hubspto.deal) -> TERMINATE("d")"#;
        assert!(codes(flow).contains(&"undeclared-object"));
        let src = format!("spec T {{ in: a: str out: b: str flow {{ {flow} }} }}");
        let parsed = parse(&src).unwrap();
        let diags = validate(&parsed.spec, &parsed.state_lines);
        assert!(!diags.iter().any(|d| d.code == "undeclared-object"));
    }

    #[test]
    fn coverage_lists_rules_that_guard_nothing() {
        let (spec, _) = spec_with(r#"state S -> call(Bash, "x") -> TERMINATE("d")"#);
        let cov = coverage(&spec);
        assert!(cov.rules.iter().all(|(_, states)| states.is_empty()));
        assert_eq!(
            cov.untyped_calls,
            vec![("S".to_string(), "Bash".to_string())]
        );
    }
}
