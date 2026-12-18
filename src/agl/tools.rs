//! Tool-name patterns for `requires:` entries.
//!
//! One `requires:` entry is a tool name, or alternatives joined by ` | `
//! (any one satisfies it). A name may contain `*`, which matches any run of
//! characters. Matching ignores case. This exists because MCP tool names vary
//! by install: the server prefix (`mcp__plugin_linear_linear__`,
//! `mcp__claude_ai_Linear__`) and the tool's own spelling (`list_issues`,
//! `ListIssues`) both change between plugin versions.
//!
//! An entry with neither `|` nor `*` is an ordinary exact name, so specs that
//! use no patterns compile exactly as before.

/// The alternatives of one entry, trimmed, in order.
pub fn alternatives(entry: &str) -> Vec<&str> {
    entry
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// True when the entry is anything other than one plain name.
pub fn is_pattern(entry: &str) -> bool {
    entry.contains('|') || entry.contains('*')
}

/// Case-insensitive glob where `*` matches any run of characters.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let pattern = pattern.to_lowercase();
    let name = name.to_lowercase();
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let first = parts[0];
    let last = parts[parts.len() - 1];
    if !name.starts_with(first) || name.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    true
}

/// Does a state's `call(<function>, ...)` target satisfy this entry? A
/// target that names one of the entry's alternatives verbatim always does
/// (a spec can call `mcp__*linear*__list_issues` and require it by the same
/// string); a concrete name does when an alternative's glob matches it.
pub fn entry_matches(entry: &str, function: &str) -> bool {
    alternatives(entry)
        .iter()
        .any(|alt| alt.eq_ignore_ascii_case(function) || glob_match(alt, function))
}

/// Every alternative of every entry, flat and de-duplicated, for the places
/// that need names and not patterns of alternatives (`allowed-tools:`, a
/// subagent's `tools:`). Globs stay as written.
pub fn expand(requires: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in requires {
        for alt in alternatives(entry) {
            if !out.iter().any(|o| o.eq_ignore_ascii_case(alt)) {
                out.push(alt.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_any_run_and_ignores_case() {
        assert!(glob_match(
            "mcp__*linear*__list_issues",
            "mcp__plugin_linear_linear__list_issues"
        ));
        assert!(glob_match(
            "mcp__*linear*__listissues",
            "mcp__claude_ai_Linear__ListIssues"
        ));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("a*b*c", "aXXbYYc"));
        assert!(!glob_match("a*b*c", "aXXcYYb"));
        assert!(!glob_match("mcp__*linear*__x", "mcp__slack__x"));
        assert!(!glob_match("ab*ba", "aba"));
    }

    #[test]
    fn plain_name_is_exact() {
        assert!(glob_match("Bash", "bash"));
        assert!(!glob_match("Bash", "Bash2"));
        assert!(!is_pattern("Bash"));
        assert!(is_pattern("a | b"));
        assert!(is_pattern("mcp__*__x"));
    }

    #[test]
    fn entry_matches_any_alternative_or_its_own_text() {
        let e = "mcp__*linear*__list_issues | mcp__*linear*__ListIssues";
        assert!(entry_matches(e, "mcp__plugin_linear_linear__ListIssues"));
        assert!(entry_matches(e, "mcp__*linear*__list_issues"));
        assert!(!entry_matches(e, "mcp__slack__list_issues"));
    }

    #[test]
    fn expand_flattens_and_dedupes() {
        let r = vec!["Bash".to_string(), "a | b".to_string(), "B | c".to_string()];
        assert_eq!(expand(&r), vec!["Bash", "a", "b", "c"]);
    }
}
