//! Strict semantic/structural validation for kazam page YAML.
//!
//! serde deserialization catches type errors and missing required fields.
//! This layer catches everything serde can't:
//!   - Component-specific rules (card_grid needs at least one card, etc.)
//!   - Enum value validation (valid theme names, shell types, color names)
//!   - Structural rules (deck pages need slides, non-deck pages need components)
//!   - Cross-references (nav hrefs should point to existing pages)
//!   - Freshness field format validation
//!
//! All validation errors are returned as structured [`ValidationError`] values.
//! The caller decides whether to surface them as JSON or pretty-printed text.

use std::collections::HashSet;
use std::path::Path;

use crate::types::{Component, Page, Shell, SiteConfig, Slide};

// ── Error type ────────────────────────────────────────

#[derive(serde::Serialize, Debug)]
pub struct ValidationError {
    /// Source file that contains the error.
    pub file: String,
    /// YAML keypath, e.g. `components[2].cards[0].title`.
    pub path: String,
    /// Short category: `"missing_field"`, `"invalid_value"`, `"structural"`,
    /// `"cross_reference"`, `"format"`.
    pub error_type: String,
    /// Human-readable explanation.
    pub message: String,
    /// Optional hint to help an agent self-correct.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    /// `"error"` blocks builds and fails `kazam validate`. `"warning"` is
    /// reported and returned to callers but never changes exit status: it
    /// is guidance the author should act on, not a broken page.
    pub severity: String,
}

pub const SEVERITY_ERROR: &str = "error";
pub const SEVERITY_WARNING: &str = "warning";

impl ValidationError {
    fn new(
        file: impl Into<String>,
        path: impl Into<String>,
        error_type: impl Into<String>,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) -> Self {
        ValidationError {
            file: file.into(),
            path: path.into(),
            error_type: error_type.into(),
            message: message.into(),
            suggestion,
            severity: SEVERITY_ERROR.into(),
        }
    }

    pub(crate) fn warning(
        file: impl Into<String>,
        path: impl Into<String>,
        error_type: impl Into<String>,
        message: impl Into<String>,
        suggestion: Option<String>,
    ) -> Self {
        let mut e = Self::new(file, path, error_type, message, suggestion);
        e.severity = SEVERITY_WARNING.into();
        e
    }

    pub fn is_error(&self) -> bool {
        self.severity != SEVERITY_WARNING
    }
}

/// True when any entry would fail a build. Warnings alone never do.
pub fn has_errors(errors: &[ValidationError]) -> bool {
    errors.iter().any(ValidationError::is_error)
}

// ── Public entry points ───────────────────────────────

/// Validate page YAML text: semantic rules on the parsed [`Page`] plus shape
/// rules on the raw YAML value. `site_rules` come from `kazam.yaml`.
pub fn validate_source(
    file: &str,
    content: &str,
    page: &Page,
    site_rules: &[crate::shape::ShapeRule],
) -> Vec<ValidationError> {
    let mut errors = validate_page(file, page);
    errors.extend(check_hash_truncation(file, content));
    if let Ok(value) = serde_yaml::from_str::<serde_yaml::Value>(content) {
        let (rules, problems) = crate::shape::rules_for(file, site_rules);
        errors.extend(problems);
        errors.extend(crate::shape::check_page(file, &value, &rules));
    }
    errors
}

/// Every deck slide should say what it is about: a `title`, or a first
/// component that carries a heading (header, section, hero_banner). A
/// `label` alone only reaches the nav bar.
fn validate_slide_titles(file: &str, slides: &[Slide], errors: &mut Vec<ValidationError>) {
    for (i, slide) in slides.iter().enumerate() {
        if slide.title.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            continue;
        }
        let headed = matches!(
            slide.components.first(),
            Some(Component::Header { .. })
                | Some(Component::HeroBanner { .. })
                | Some(Component::Section {
                    heading: Some(_),
                    ..
                })
        );
        if !headed {
            errors.push(ValidationError::warning(
                file,
                format!("slides[{}]", i),
                "shape",
                format!(
                    "Slide \"{}\" has no title, so the slide itself never says what it is about.",
                    slide.label
                ),
                Some("Add title: (under about 8 words), or start the slide with a header or a section with a heading.".into()),
            ));
        }
    }
}

/// Words that can't end a sentence: a value cut off after one of these
/// was almost certainly truncated by a ` #` comment.
const DANGLING_WORDS: &[&str] = &[
    "a", "an", "the", "to", "of", "for", "with", "and", "or", "in", "on", "at", "by", "from",
    "into", "via", "see", "per",
];

/// Warn on plain (unquoted) scalars that an unquoted ` #` cuts short: YAML
/// reads the rest of the line as a comment, so
/// `detail: Route findings to #security-alerts` renders "Route findings
/// to". Flags a ` #` followed directly by text (a channel, ticket or
/// heading reference, not a `# note`) or a value left ending in a dangling
/// word. Block scalars (`|`, `>`) are skipped: `#` is literal there.
pub(crate) fn check_hash_truncation(file: &str, content: &str) -> Vec<ValidationError> {
    let mut out = Vec::new();
    let mut block_indent: Option<usize> = None;
    for (n, line) in content.lines().enumerate() {
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim_start();
        if let Some(bi) = block_indent {
            if trimmed.is_empty() || indent > bi {
                continue;
            }
            block_indent = None;
        }
        if trimmed.starts_with('#') {
            continue;
        }
        // Strip a list marker, then a `key:` prefix, to reach the value.
        let item = trimmed.strip_prefix("- ").unwrap_or(trimmed);
        let value = match item.find(": ") {
            Some(i) if !item[..i].contains(' ') || item[..i].starts_with('"') => &item[i + 2..],
            _ if trimmed.starts_with("- ") => item,
            _ => {
                if item.ends_with(':') {
                    continue;
                }
                item
            }
        };
        let v = value.trim_start();
        if v.starts_with(['|', '>']) {
            block_indent = Some(indent);
            continue;
        }
        if v.is_empty() || v.starts_with(['"', '\'', '[', '{', '&', '*', '!', '#']) {
            continue;
        }
        let Some(pos) = v.find(" #") else { continue };
        let kept = v[..pos].trim_end();
        let rest = &v[pos + 2..];
        let glued = rest.chars().next().is_some_and(|c| !c.is_whitespace());
        let last = kept.rsplit(' ').next().unwrap_or("").to_ascii_lowercase();
        let dangling = DANGLING_WORDS.contains(&last.as_str());
        if glued || dangling {
            out.push(ValidationError::warning(
                file,
                format!("line {}", n + 1),
                "yaml_comment",
                format!(
                    "Unquoted ` #` starts a YAML comment, so this value ends at \"{}\" and \"#{}\" is dropped.",
                    kept,
                    rest.trim_end()
                ),
                Some("Quote the whole value, or use a block scalar (|).".into()),
            ));
        }
    }
    out
}

/// Walk up from `path` to the nearest `kazam.yaml` and read its
/// `shape_rules`. Missing or unparsable config means no site rules.
pub fn site_shape_rules_for(path: &Path) -> Vec<crate::shape::ShapeRule> {
    let mut dir = path.parent().map(Path::to_path_buf);
    while let Some(d) = dir {
        let cfg = d.join("kazam.yaml");
        if cfg.exists() {
            return std::fs::read_to_string(&cfg)
                .ok()
                .and_then(|s| serde_yaml::from_str::<SiteConfig>(&s).ok())
                .map(|c| c.shape_rules)
                .unwrap_or_default();
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    Vec::new()
}

/// Validate a single parsed [`Page`] against semantic rules.
/// `file` is included in every error for traceability. Shape rules need the
/// raw YAML; use [`validate_source`] when you have it.
pub fn validate_page(file: &str, page: &Page) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    validate_shell_structure(file, page, &mut errors);
    if let Some(components) = &page.components {
        validate_components(file, "components", components, &mut errors);
        validate_sequence_ids(file, components, &mut errors);
    }
    if let Some(slides) = &page.slides {
        for (i, slide) in slides.iter().enumerate() {
            let path = format!("slides[{}].components", i);
            validate_components(file, &path, &slide.components, &mut errors);
        }
        if matches!(page.shell, Shell::Deck) {
            validate_slide_density(file, slides, &mut errors);
            validate_slide_titles(file, slides, &mut errors);
        }
    }
    if let Some(fv) = &page.freshness {
        if let Some(freshness) = fv.as_full() {
            validate_freshness(file, "freshness", freshness, &mut errors);
        }
    }
    let mut call_logs = 0;
    if let Some(components) = &page.components {
        count_call_logs(components, &mut call_logs);
    }
    for slide in page.slides.iter().flatten() {
        count_call_logs(&slide.components, &mut call_logs);
    }
    if call_logs > 1 {
        errors.push(ValidationError::warning(
            file,
            "components",
            "shape",
            format!("page has {} call_log components", call_logs),
            Some("Card ids (call-<date>) are page-level, so #call-<date> links assume one call_log per page.".into()),
        ));
    }
    validate_pack(file, page, &mut errors);
    validate_skill(file, page, &mut errors);
    errors
}

fn count_call_logs(components: &[Component], n: &mut u32) {
    for c in components {
        match c {
            Component::CallLog { items, .. } => {
                *n += 1;
                for i in items {
                    count_call_logs(&i.components, n);
                }
            }
            Component::Section { components, .. } | Component::Box { components, .. } => {
                count_call_logs(components, n)
            }
            Component::Columns { columns, .. } => {
                for col in columns {
                    count_call_logs(col, n);
                }
            }
            Component::Grid { children, .. } => {
                for ch in children {
                    count_call_logs(std::slice::from_ref(&ch.component), n);
                }
            }
            Component::Tabs { tabs, .. } => {
                for t in tabs {
                    count_call_logs(&t.components, n);
                }
            }
            Component::Accordion { items, .. } => {
                for i in items {
                    count_call_logs(&i.components, n);
                }
            }
            _ => {}
        }
    }
}

/// Skill pages (`skill:` present) carry agent procedures. Every ```agl fence
/// in their markdown runs through the AGL static analyzer - parse, then
/// reachability / terminal completeness / branch integrity / invariant
/// soundness - so a broken graph never saves. Fences must be self-contained:
/// imports resolve against a local specs hub that servers don't have.
/// Analyzer warnings don't block saves; agents can run `kazam agl validate`
/// for the full report.
fn validate_skill(file: &str, page: &Page, errors: &mut Vec<ValidationError>) {
    if page.skill.is_none() {
        return;
    }

    fn collect_markdown<'a>(components: &'a [Component], out: &mut Vec<&'a str>) {
        for c in components {
            match c {
                Component::Markdown { body, .. } => out.push(body),
                Component::Section { components, .. } | Component::Box { components, .. } => {
                    collect_markdown(components, out)
                }
                Component::Columns { columns, .. } => {
                    for col in columns {
                        collect_markdown(col, out);
                    }
                }
                Component::Grid { children, .. } => {
                    for child in children {
                        collect_markdown(std::slice::from_ref(&child.component), out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut bodies: Vec<&str> = Vec::new();
    if let Some(components) = &page.components {
        collect_markdown(components, &mut bodies);
    }

    if bodies.iter().all(|b| b.trim().is_empty()) {
        errors.push(ValidationError::new(
            file,
            "skill",
            "skill",
            "skill pages need at least one non-empty markdown component - that's the procedure agents follow",
            Some("Add a markdown component with the skill's steps (or an ```agl fence), or remove the skill: block.".into()),
        ));
        return;
    }

    let mut fence_idx = 0;
    for body in bodies {
        for fence in extract_agl_fences(body) {
            fence_idx += 1;
            let path = format!("skill.flow[{}]", fence_idx);
            let parsed = match crate::agl::parser::parse(&fence) {
                Ok(parsed) => parsed,
                Err(e) => {
                    errors.push(ValidationError::new(
                        file,
                        path,
                        "skill",
                        format!("agl parse error (fence line {}): {}", e.line, e.message),
                        Some("Fix the AGL syntax - run `kazam agl validate` on the fence for the full report.".into()),
                    ));
                    continue;
                }
            };
            if !parsed.imports.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    path,
                    "skill",
                    "agl fences in skill pages must be self-contained - imports resolve against a local specs hub the server doesn't have",
                    Some("Inline the imported invariants into the fence.".into()),
                ));
                continue;
            }
            for d in crate::agl::validator::validate(&parsed.spec, &parsed.state_lines) {
                if d.severity == crate::agl::validator::Severity::Error {
                    errors.push(ValidationError::new(
                        file,
                        path.clone(),
                        "skill",
                        format!("agl {}: {} ({})", d.code, d.message, d.location),
                        Some("Fix the flow graph - run `kazam agl validate` for the full report including warnings.".into()),
                    ));
                }
            }
        }
    }
}

/// Pulls the contents of every ```agl fenced block out of a markdown body.
fn extract_agl_fences(body: &str) -> Vec<String> {
    let mut fences = Vec::new();
    let mut current: Option<String> = None;
    for line in body.lines() {
        let trimmed = line.trim();
        match &mut current {
            None => {
                if trimmed == "```agl" {
                    current = Some(String::new());
                }
            }
            Some(buf) => {
                if trimmed == "```" {
                    fences.push(std::mem::take(buf));
                    current = None;
                } else {
                    buf.push_str(line);
                    buf.push('\n');
                }
            }
        }
    }
    fences
}

/// Pack pages (`pack:` present) must actually be installable: at least one
/// non-empty markdown component reachable the way `kazam install` collects
/// them (top level or nested in sections), and only known target names.
fn validate_pack(file: &str, page: &Page, errors: &mut Vec<ValidationError>) {
    let Some(pack) = &page.pack else { return };

    const VALID_TARGETS: [&str; 7] = [
        "claude", "cursor", "agents", "windsurf", "copilot", "gemini", "aider",
    ];
    for (i, target) in pack.targets.iter().enumerate() {
        if !VALID_TARGETS.contains(&target.as_str()) {
            errors.push(ValidationError::new(
                file,
                format!("pack.targets[{}]", i),
                "invalid_value",
                format!("unknown pack target \"{}\"", target),
                Some(format!(
                    "Valid targets: {}. Omit targets: to write all.",
                    VALID_TARGETS.join(", ")
                )),
            ));
        }
    }

    fn has_installable_markdown(components: &[Component]) -> bool {
        components.iter().any(|c| match c {
            Component::Markdown { body, .. } => !body.trim().is_empty(),
            Component::Section { components, .. } | Component::Box { components, .. } => {
                has_installable_markdown(components)
            }
            Component::Columns { columns, .. } => {
                columns.iter().any(|col| has_installable_markdown(col))
            }
            Component::Grid { children, .. } => children
                .iter()
                .any(|ch| has_installable_markdown(std::slice::from_ref(&ch.component))),
            _ => false,
        })
    }

    let ok = page
        .components
        .as_deref()
        .is_some_and(has_installable_markdown);
    if !ok {
        errors.push(ValidationError::new(
            file,
            "pack",
            "structural",
            "pack pages need at least one non-empty markdown component - that's what `kazam install` compiles into tool config files",
            Some("Add a markdown component (top level or inside a section) with the pack's rules, or remove the pack: block.".into()),
        ));
    }

    use crate::types::{MatchMode, PackHook};
    for (i, hook) in pack.hooks.iter().enumerate() {
        let path = format!("pack.hooks[{}]", i);
        match hook {
            PackHook::BlockOnMatch { patterns, mode, .. } => {
                if patterns.is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        &path,
                        "structural",
                        "block_on_match needs at least one pattern",
                        None,
                    ));
                }
                if *mode == MatchMode::Regex {
                    errors.push(ValidationError::new(
                        file,
                        &path,
                        "invalid_value",
                        "regex match mode is not supported yet; use substring or word patterns",
                        None,
                    ));
                }
            }
            PackHook::Allowlist { allow, .. } if allow.is_empty() => {
                errors.push(ValidationError::new(
                    file,
                    &path,
                    "structural",
                    "allowlist needs at least one allowed value",
                    None,
                ));
            }
            _ => {}
        }
    }
}

/// Validate a single YAML file. Parses it as a [`Page`] and runs semantic
/// checks. No cross-reference or site config validation (those need the full
/// directory). Useful for pre-write validation in curata's API layer.
pub fn validate_single_file(path: &Path) -> Vec<ValidationError> {
    let file_str = path.display().to_string();

    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            return vec![ValidationError::new(
                &file_str,
                "",
                "format",
                format!("Could not read file: {}", e),
                None,
            )];
        }
    };

    let page: Page = match serde_yaml::from_str(&content) {
        Ok(p) => p,
        Err(e) => {
            return vec![ValidationError::new(
                &file_str,
                "",
                "format",
                format!("YAML parse error: {}", e),
                Some("Check YAML syntax and required fields (title:, shell:).".into()),
            )];
        }
    };

    let site_rules = site_shape_rules_for(path);
    validate_source(&file_str, &content, &page, &site_rules)
}

/// Validate a site directory. Parses every `.yaml` file (skipping `kazam.yaml`
/// and `404.yaml`), validates each page, and checks nav cross-references.
pub fn validate_dir(dir: &Path) -> Vec<ValidationError> {
    use std::fs;
    use walkdir::WalkDir;

    let mut errors = Vec::new();

    // Load site config for cross-reference checks.
    let config_path = dir.join("kazam.yaml");
    let config: SiteConfig = if config_path.exists() {
        match fs::read_to_string(&config_path)
            .ok()
            .and_then(|s| serde_yaml::from_str(&s).ok())
        {
            Some(c) => c,
            None => {
                errors.push(ValidationError::new(
                    config_path.display().to_string(),
                    "",
                    "format",
                    "kazam.yaml could not be parsed",
                    Some("Check YAML syntax and required fields (name:).".into()),
                ));
                SiteConfig::default()
            }
        }
    } else {
        SiteConfig::default()
    };

    // Collect all page hrefs (stem-relative, html extension) so we can check
    // nav cross-references. We convert `foo/bar.yaml` → `foo/bar.html`.
    let mut known_pages: HashSet<String> = HashSet::new();

    // First pass: collect pages, parse, validate individually.
    for entry in WalkDir::new(dir)
        .follow_links(true)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() > 0 {
                if let Some(name) = e.file_name().to_str() {
                    if name.starts_with('.') || name == "_site" || name == "prompts" {
                        return false;
                    }
                }
            }
            true
        })
        .flatten()
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().map(|e| e != "yaml").unwrap_or(true) {
            continue;
        }
        let fname = path.file_name().unwrap_or_default();
        if fname == "kazam.yaml" || fname == "404.yaml" {
            continue;
        }

        let rel = match path.strip_prefix(dir) {
            Ok(r) => r,
            Err(_) => continue,
        };

        // Record as a known page (html path).
        let html_path = rel
            .with_extension("html")
            .to_string_lossy()
            .replace('\\', "/");
        known_pages.insert(html_path);

        let file_str = rel.to_string_lossy().to_string();

        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                errors.push(ValidationError::new(
                    &file_str,
                    "",
                    "format",
                    format!("Could not read file: {}", e),
                    None,
                ));
                continue;
            }
        };

        let page: Page = match serde_yaml::from_str(&content) {
            Ok(p) => p,
            Err(e) => {
                errors.push(ValidationError::new(
                    &file_str,
                    "",
                    "format",
                    format!("YAML parse error: {}", e),
                    Some("Check YAML syntax and required fields (title:, shell:).".into()),
                ));
                continue;
            }
        };

        errors.extend(validate_source(
            &file_str,
            &content,
            &page,
            &config.shape_rules,
        ));
    }

    // Second pass: nav cross-references.
    if let Some(nav) = &config.nav {
        validate_nav_links("kazam.yaml", "nav", nav, &known_pages, &mut errors);
    }

    // Validate site config theme value.
    validate_site_config("kazam.yaml", &config, &mut errors);

    errors
}

// ── Site config validation ────────────────────────────

fn validate_site_config(file: &str, config: &SiteConfig, errors: &mut Vec<ValidationError>) {
    // Valid theme names.
    const VALID_THEMES: &[&str] = &[
        "dark", "light", "red", "orange", "yellow", "green", "teal", "blue", "indigo", "violet",
    ];
    if let Some(theme) = &config.theme {
        if !VALID_THEMES.contains(&theme.as_str()) {
            errors.push(ValidationError::new(
                file,
                "theme",
                "invalid_value",
                format!(
                    "Unknown theme {:?}. Valid themes: {}",
                    theme,
                    VALID_THEMES.join(", ")
                ),
                Some(format!("Set theme to one of: {}", VALID_THEMES.join(", "))),
            ));
        }
    }
}

// ── Shell / structure validation ──────────────────────

fn validate_shell_structure(file: &str, page: &Page, errors: &mut Vec<ValidationError>) {
    match page.shell {
        Shell::Deck => {
            // Deck pages must have slides.
            if page.slides.as_ref().map(|s| s.is_empty()).unwrap_or(true) {
                errors.push(ValidationError::new(
                    file,
                    "slides",
                    "structural",
                    "shell: deck pages must have at least one slide under slides:",
                    Some(
                        "Add a slides: list with at least one item (label: + components:).".into(),
                    ),
                ));
            }
            // Deck pages should not have top-level components.
            if page
                .components
                .as_ref()
                .map(|c| !c.is_empty())
                .unwrap_or(false)
            {
                errors.push(ValidationError::new(
                    file,
                    "components",
                    "structural",
                    "shell: deck pages use slides:, not top-level components:",
                    Some("Move components into slides[N].components:.".into()),
                ));
            }
        }
        Shell::Hub => {
            // Hub pages render components like standard pages and need a
            // hub: block for the masthead.
            if page
                .components
                .as_ref()
                .map(|c| c.is_empty())
                .unwrap_or(true)
            {
                errors.push(ValidationError::new(
                    file,
                    "components",
                    "structural",
                    "shell: hub pages must have at least one component under components:",
                    Some("Add a components: list.".into()),
                ));
            }
            if page.hub.is_none() {
                errors.push(ValidationError::new(
                    file,
                    "hub",
                    "structural",
                    "shell: hub pages need a hub: block (name + pages) for the masthead",
                    Some("Add hub: with name: and a pages: list of {label, href}.".into()),
                ));
            }
        }
        Shell::Standard | Shell::Document => {
            // Non-deck pages must have components.
            if page
                .components
                .as_ref()
                .map(|c| c.is_empty())
                .unwrap_or(true)
            {
                errors.push(ValidationError::new(
                    file,
                    "components",
                    "structural",
                    "page must have at least one component under components:",
                    Some("Add a components: list. Start with - type: header, title: ...".into()),
                ));
            }
            // Non-deck pages should not have slides.
            if page.slides.as_ref().map(|s| !s.is_empty()).unwrap_or(false) {
                errors.push(ValidationError::new(
                    file,
                    "slides",
                    "structural",
                    "slides: is only used by shell: deck pages",
                    Some("Remove slides: or change shell to deck.".into()),
                ));
            }
        }
    }
}

// ── Slide density validation ─────────────────────────

const SLIDE_DENSITY_LIMIT: u32 = 9;

fn component_height_cost(c: &Component) -> u32 {
    match c {
        Component::Header { subtitle, .. } => {
            if subtitle.is_some() {
                2
            } else {
                1
            }
        }
        Component::Callout { .. } => 2,
        Component::Blockquote { .. } => 2,
        Component::StatGrid { stats, .. } => 2 + (stats.len() as u32 / 5),
        Component::CardGrid { cards, .. } => 1 + cards.len() as u32,
        Component::SelectableGrid { cards, .. } => 2 + (cards.len() as u32 / 3),
        Component::Steps { items, .. } => 1 + items.len() as u32,
        Component::Table { rows, .. } => 2 + rows.len() as u32,
        Component::Pipeline { .. } => 5,
        Component::SplitCompare { .. } => 4,
        Component::Chart { .. } => 4,
        Component::Radar { .. } => 4,
        Component::Sankey { .. } => 4,
        Component::Graph { .. } => 4,
        Component::Architecture { .. } => 4,
        Component::Quadrant { .. } => 4,
        Component::OrgChart { .. } => 5,
        Component::Venn { .. } => 3,
        Component::Timeline { items, .. } => 1 + items.len() as u32,
        Component::EventTimeline { events, .. } => 2 + events.len() as u32,
        Component::DefinitionList { items, .. } => 1 + items.len() as u32,
        Component::Accordion { items, .. } => 1 + items.len() as u32,
        Component::CallLog { items, limit, .. } => {
            1 + items
                .len()
                .min(limit.unwrap_or(crate::types::CALL_LOG_DEFAULT_LIMIT).max(1) as usize)
                as u32
        }
        Component::BeforeAfter { items, .. } => 2 + items.len() as u32,
        Component::Columns { columns, .. } => columns
            .iter()
            .map(|col| col.iter().map(component_height_cost).sum::<u32>())
            .max()
            .unwrap_or(0),
        Component::Section { components, .. } => {
            1 + components.iter().map(component_height_cost).sum::<u32>()
        }
        Component::Box {
            body, components, ..
        } => {
            1 + body.as_deref().map_or(0, |b| b.lines().count() as u32 / 4)
                + components.iter().map(component_height_cost).sum::<u32>()
        }
        Component::Grid {
            columns, children, ..
        } => {
            let total: u32 = children
                .iter()
                .map(|c| component_height_cost(&c.component))
                .sum();
            total.div_ceil((*columns).max(1))
        }
        Component::Connector { .. } => 1,
        Component::Tabs { tabs, .. } => 2 + tabs.len().min(1) as u32,
        Component::Markdown { body, .. } => 1 + (body.lines().count() as u32 / 4),
        Component::Code { code, .. } => 2 + (code.lines().count() as u32 / 3),
        Component::Image { .. } | Component::Embed { .. } => 4,
        Component::Gauge { items, .. } => 2 + items.len() as u32,
        Component::TierSummary { .. } => 4,
        Component::JourneyTrack { .. } => 4,
        Component::HealthBreakdown { items, .. } => 1 + items.len() as u32,
        Component::NextSteps { steps, .. } => 1 + steps.len() as u32,
        Component::RuleList { items, .. } => 1 + items.len() as u32,
        Component::Tree { .. } => 4,
        Component::PriorityQueue { items, .. } => 2 + items.len() as u32,
        _ => 1,
    }
}

fn validate_slide_density(file: &str, slides: &[Slide], errors: &mut Vec<ValidationError>) {
    for (i, slide) in slides.iter().enumerate() {
        let mut cost: u32 = slide.components.iter().map(component_height_cost).sum();
        // The slide header (eyebrow + title + optional subtitle) is not a
        // component but still consumes vertical space; count it toward density.
        if slide.title.is_some() || slide.eyebrow.is_some() {
            cost += if slide.subtitle.is_some() { 2 } else { 1 };
        }
        if cost > SLIDE_DENSITY_LIMIT {
            errors.push(ValidationError::new(
                file,
                format!("slides[{}]", i),
                "density",
                format!(
                    "Slide {:?} has ~{} content units (limit {}). Content will likely overflow the viewport.",
                    slide.label, cost, SLIDE_DENSITY_LIMIT
                ),
                Some("Split into two slides, or remove components to fit one screen.".into()),
            ));
        }
    }
}

// ── Component validation ──────────────────────────────

fn validate_components(
    file: &str,
    path_prefix: &str,
    components: &[Component],
    errors: &mut Vec<ValidationError>,
) {
    for (i, component) in components.iter().enumerate() {
        let path = format!("{}[{}]", path_prefix, i);
        validate_component(file, &path, component, errors);
    }
}

/// Collect every explicit `id` in the tree. Sequence targets and highlights
/// must name one of these, so authors get a page-level error instead of a
/// silently inert walkthrough.
fn collect_ids(components: &[Component], out: &mut Vec<String>) {
    for c in components {
        match c {
            Component::Header { id: Some(id), .. }
            | Component::Section { id: Some(id), .. }
            | Component::Grid { id: Some(id), .. }
            | Component::Box { id: Some(id), .. }
            | Component::Sequence { id: Some(id), .. }
            | Component::TierSummary { id: Some(id), .. }
            | Component::JourneyTrack { id: Some(id), .. }
            | Component::HealthBreakdown { id: Some(id), .. }
            | Component::NextSteps { id: Some(id), .. } => out.push(id.trim().to_string()),
            _ => {}
        }
        match c {
            Component::Section { components, .. } | Component::Box { components, .. } => {
                collect_ids(components, out)
            }
            Component::Columns { columns, .. } => {
                for col in columns {
                    collect_ids(col, out);
                }
            }
            Component::Grid { children, .. } => {
                for ch in children {
                    collect_ids(std::slice::from_ref(&ch.component), out);
                }
            }
            Component::Tabs { tabs, .. } => {
                for t in tabs {
                    collect_ids(&t.components, out);
                }
            }
            Component::Accordion { items, .. } => {
                for i in items {
                    collect_ids(&i.components, out);
                }
            }
            Component::CallLog { items, .. } => {
                for i in items {
                    collect_ids(&i.components, out);
                }
            }
            _ => {}
        }
    }
}

type SeqRef<'a> = (String, &'a str, &'a [crate::types::SeqStep]);

fn collect_sequences<'a>(components: &'a [Component], prefix: &str, out: &mut Vec<SeqRef<'a>>) {
    for (i, c) in components.iter().enumerate() {
        let path = format!("{}[{}]", prefix, i);
        match c {
            Component::Sequence { target, steps, .. } => out.push((path, target, steps)),
            Component::Section { components, .. } | Component::Box { components, .. } => {
                collect_sequences(components, &format!("{}.components", path), out)
            }
            Component::Columns { columns, .. } => {
                for (ci, col) in columns.iter().enumerate() {
                    collect_sequences(col, &format!("{}.columns[{}]", path, ci), out);
                }
            }
            Component::Grid { children, .. } => {
                for (ci, ch) in children.iter().enumerate() {
                    collect_sequences(
                        std::slice::from_ref(&ch.component),
                        &format!("{}.children[{}].component", path, ci),
                        out,
                    );
                }
            }
            _ => {}
        }
    }
}

fn validate_sequence_ids(file: &str, components: &[Component], errors: &mut Vec<ValidationError>) {
    let mut seqs = Vec::new();
    collect_sequences(components, "components", &mut seqs);
    if seqs.is_empty() {
        return;
    }
    let mut ids = Vec::new();
    collect_ids(components, &mut ids);
    for (path, target, steps) in seqs {
        if !ids.iter().any(|i| i == target.trim()) {
            errors.push(ValidationError::new(
                file,
                format!("{}.target", path),
                "cross_reference",
                format!(
                    "sequence target '{}' matches no component id on this page",
                    target
                ),
                Some("Give the grid, box, or section an explicit id: and reference that.".into()),
            ));
        }
        for (si, step) in steps.iter().enumerate() {
            for (hi, h) in step.highlight.iter().enumerate() {
                if !ids.iter().any(|i| i == h.trim()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.steps[{}].highlight[{}]", path, si, hi),
                        "cross_reference",
                        format!("highlight id '{}' matches no component id on this page", h),
                        Some("Add id: to the box or grid child you want to bring forward.".into()),
                    ));
                }
            }
        }
    }
}

/// Grids nested more than this many levels deep (grid inside grid inside
/// grid) are almost always an authoring mistake and unreadable on a page.
const MAX_GRID_DEPTH: usize = 3;

fn grid_depth(component: &Component) -> usize {
    match component {
        Component::Grid { children, .. } => {
            1 + children
                .iter()
                .map(|c| grid_depth(&c.component))
                .max()
                .unwrap_or(0)
        }
        Component::Section { components, .. } | Component::Box { components, .. } => {
            components.iter().map(grid_depth).max().unwrap_or(0)
        }
        Component::Columns { columns, .. } => columns
            .iter()
            .flat_map(|col| col.iter().map(grid_depth))
            .max()
            .unwrap_or(0),
        _ => 0,
    }
}

fn validate_grid(
    file: &str,
    path: &str,
    columns: u32,
    rows: Option<u32>,
    children: &[crate::types::GridChild],
    errors: &mut Vec<ValidationError>,
) {
    if columns == 0 {
        errors.push(ValidationError::new(
            file,
            format!("{}.columns", path),
            "invalid_value",
            "grid columns must be at least 1",
            None,
        ));
        return;
    }
    if children.is_empty() {
        errors.push(ValidationError::new(
            file,
            format!("{}.children", path),
            "missing_field",
            "grid requires at least one child",
            Some("Add children: with { col, row, component }.".into()),
        ));
        return;
    }

    // Occupancy pass. Pinned children claim their cells first; auto-flow
    // children then take the first free cell in row-major order, which is
    // how CSS grid places them, so overlap detection matches the render.
    let mut occupied: std::collections::HashMap<(u32, u32), usize> = Default::default();
    for (i, child) in children.iter().enumerate() {
        let cpath = format!("{}.children[{}]", path, i);
        let colspan = child.colspan.max(1);
        let rowspan = child.rowspan.max(1);
        if let Some(c) = child.col {
            if c == 0 || c + colspan - 1 > columns {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.col", cpath),
                    "invalid_value",
                    format!(
                        "child {} spans columns {}..{} but grid has {} column{}",
                        i,
                        c,
                        c + colspan - 1,
                        columns,
                        if columns == 1 { "" } else { "s" }
                    ),
                    Some("Lower col or colspan, or raise grid columns.".into()),
                ));
                continue;
            }
        }
        if let (Some(r), Some(rows)) = (child.row, rows) {
            if r == 0 || r + rowspan - 1 > rows {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.row", cpath),
                    "invalid_value",
                    format!(
                        "child {} spans rows {}..{} but grid has {} row{}",
                        i,
                        r,
                        r + rowspan - 1,
                        rows,
                        if rows == 1 { "" } else { "s" }
                    ),
                    Some("Lower row or rowspan, or raise grid rows.".into()),
                ));
                continue;
            }
        }
        if let (Some(c), Some(r)) = (child.col, child.row) {
            for dc in 0..colspan {
                for dr in 0..rowspan {
                    if let Some(prev) = occupied.insert((c + dc, r + dr), i) {
                        errors.push(ValidationError::new(
                            file,
                            cpath.clone(),
                            "structural",
                            format!(
                                "child {} overlaps child {} at col {} row {}",
                                i,
                                prev,
                                c + dc,
                                r + dr
                            ),
                            Some(
                                "Give each child its own cells, or drop col/row to auto-flow."
                                    .into(),
                            ),
                        ));
                    }
                }
            }
        }
    }
    for (i, child) in children.iter().enumerate() {
        validate_component(
            file,
            &format!("{}.children[{}].component", path, i),
            &child.component,
            errors,
        );
    }

    let depth = 1 + children
        .iter()
        .map(|c| grid_depth(&c.component))
        .max()
        .unwrap_or(0);
    if depth > MAX_GRID_DEPTH {
        errors.push(ValidationError::new(
            file,
            path,
            "structural",
            format!(
                "grids nest {} levels deep, max is {}",
                depth, MAX_GRID_DEPTH
            ),
            Some(
                "Flatten the layout: a box with a body usually replaces the innermost grid.".into(),
            ),
        ));
    }
}

fn validate_component(
    file: &str,
    path: &str,
    component: &Component,
    errors: &mut Vec<ValidationError>,
) {
    match component {
        Component::CardGrid { cards, .. } => {
            if cards.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.cards", path),
                    "missing_field",
                    "card_grid requires at least one card in cards:",
                    Some("Add at least one card with title: and optional description:.".into()),
                ));
            }
        }

        Component::SelectableGrid { cards, .. } => {
            if cards.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.cards", path),
                    "missing_field",
                    "selectable_grid requires at least one card in cards:",
                    Some("Add at least one card with title:.".into()),
                ));
            }
        }

        Component::Table { columns, rows, .. } => {
            if columns.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.columns", path),
                    "missing_field",
                    "table requires at least one column in columns:",
                    Some("Add columns with key: and label:.".into()),
                ));
            }
            if rows.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.rows", path),
                    "missing_field",
                    "table requires at least one row in rows:",
                    Some("Add at least one row object matching the column keys.".into()),
                ));
            }
            // Validate that each row contains all column keys.
            for (ri, row) in rows.iter().enumerate() {
                for col in columns.iter() {
                    if !row.contains_key(col.key.as_str()) {
                        errors.push(ValidationError::new(
                            file,
                            format!("{}.rows[{}]", path, ri),
                            "missing_field",
                            format!("row is missing column key {:?}", col.key),
                            Some(format!("Add {}: <value> to this row.", col.key)),
                        ));
                    }
                }
            }
        }

        Component::Chart {
            kind,
            data,
            series,
            points,
            observations,
            bin_edges,
            ..
        } => {
            match crate::chart_stats::prepare(
                *kind,
                crate::chart_stats::Input {
                    points,
                    observations,
                    bin_edges,
                },
                data.is_some() || series.is_some(),
            ) {
                Ok(Some(_)) => return,
                Err(message) => {
                    errors.push(ValidationError::new(
                        file,
                        path,
                        "invalid_chart",
                        message,
                        None,
                    ));
                    return;
                }
                Ok(None) => {}
            }
            let has_data = data.as_ref().map(|d| !d.is_empty()).unwrap_or(false);
            let has_series = series.as_ref().map(|s| !s.is_empty()).unwrap_or(false);
            if !has_data && !has_series {
                errors.push(ValidationError::new(
                    file,
                    path,
                    "missing_field",
                    "chart requires either data: (single-series) or series: (multi-series)",
                    Some("Add data: [{label: X, value: N}] for a simple chart, or series: for multi-series.".into()),
                ));
            }
            if has_data && has_series {
                errors.push(ValidationError::new(
                    file,
                    path,
                    "structural",
                    "chart cannot have both data: and series: - pick one",
                    Some("Use data: for single-series charts, series: for multi-series.".into()),
                ));
            }
        }

        Component::Timeline { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "timeline requires at least one item",
                    Some("Add items with name: and status: (completed/active/upcoming).".into()),
                ));
            }
        }

        Component::StatGrid { stats, .. } => {
            if stats.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.stats", path),
                    "missing_field",
                    "stat_grid requires at least one stat",
                    Some("Add stats with label: and value:.".into()),
                ));
            }
        }

        Component::BeforeAfter { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "before_after requires at least one item",
                    Some("Add items with title:, before:, and after:.".into()),
                ));
            }
        }

        Component::Steps { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "steps requires at least one item",
                    Some("Add items with title: and optional detail:.".into()),
                ));
            }
        }

        Component::Tabs { tabs, .. } => {
            if tabs.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.tabs", path),
                    "missing_field",
                    "tabs requires at least one tab",
                    Some("Add tabs with label: and components:.".into()),
                ));
            }
            for (ti, tab) in tabs.iter().enumerate() {
                if tab.components.is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.tabs[{}].components", path, ti),
                        "missing_field",
                        format!("tab {:?} has no components", tab.label),
                        Some("Add at least one component inside this tab.".into()),
                    ));
                } else {
                    validate_components(
                        file,
                        &format!("{}.tabs[{}].components", path, ti),
                        &tab.components,
                        errors,
                    );
                }
            }
        }

        Component::Section { components, .. } => {
            // A section can be a pure heading/anchor with no nested components - valid.
            if !components.is_empty() {
                validate_components(file, &format!("{}.components", path), components, errors);
            }
        }

        Component::Grid {
            columns,
            rows,
            children,
            ..
        } => validate_grid(file, path, *columns, *rows, children, errors),

        Component::Box {
            body, components, ..
        } => {
            let has_body = body.as_deref().is_some_and(|b| !b.trim().is_empty());
            if !has_body && components.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    path,
                    "missing_field",
                    "box needs a body: or at least one nested component",
                    Some("Add body: markdown, or components: with child blocks.".into()),
                ));
            }
            if let Component::Box { hex: Some(h), .. } = component {
                if !crate::types::valid_hex_color(h) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.hex", path),
                        "invalid_value",
                        format!("hex '{}' is not a valid color", h),
                        Some("Use #RGB, #RRGGBB, or #RRGGBBAA.".into()),
                    ));
                }
            }
            if !components.is_empty() {
                validate_components(file, &format!("{}.components", path), components, errors);
            }
        }

        Component::Connector { hex: Some(h), .. } if !crate::types::valid_hex_color(h) => {
            errors.push(ValidationError::new(
                file,
                format!("{}.hex", path),
                "invalid_value",
                format!("hex '{}' is not a valid color", h),
                Some("Use #RGB, #RRGGBB, or #RRGGBBAA.".into()),
            ));
        }
        Component::Connector { .. } => {}

        Component::Sequence { steps, .. } => {
            if steps.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.steps", path),
                    "missing_field",
                    "sequence requires at least one step",
                    Some("Add steps: with highlight: [ids] and an optional note:.".into()),
                ));
            }
            // Target and highlight ids are checked page-wide in
            // validate_sequence_ids, which needs the whole tree.
        }

        Component::Columns { columns, .. } => {
            if columns.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.columns", path),
                    "missing_field",
                    "columns requires at least one column",
                    Some("Add columns as a list of component lists.".into()),
                ));
            }
            for (ci, col_components) in columns.iter().enumerate() {
                if col_components.is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.columns[{}]", path, ci),
                        "missing_field",
                        format!("column {} has no components", ci),
                        Some("Add at least one component to each column.".into()),
                    ));
                } else {
                    validate_components(
                        file,
                        &format!("{}.columns[{}]", path, ci),
                        col_components,
                        errors,
                    );
                }
            }
        }

        Component::Accordion { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "accordion requires at least one item",
                    Some("Add items with title: and components:.".into()),
                ));
            }
            for (ai, item) in items.iter().enumerate() {
                if item.components.is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.items[{}].components", path, ai),
                        "missing_field",
                        format!("accordion item {:?} has no components", item.title),
                        Some("Add at least one component inside this accordion item.".into()),
                    ));
                } else {
                    validate_components(
                        file,
                        &format!("{}.items[{}].components", path, ai),
                        &item.components,
                        errors,
                    );
                }
            }
        }

        Component::EventTimeline { events, .. } => {
            if events.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.events", path),
                    "missing_field",
                    "event_timeline requires at least one event",
                    Some("Add events with date: and title:.".into()),
                ));
            }
            // Validate date formats.
            for (ei, event) in events.iter().enumerate() {
                if crate::freshness::parse_iso_date(&event.date).is_none() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.events[{}].date", path, ei),
                        "format",
                        format!("invalid date {:?} - must be YYYY-MM-DD", event.date),
                        Some("Use ISO date format: 2026-01-15".into()),
                    ));
                }
            }
        }

        Component::PriorityQueue { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "priority_queue requires at least one item",
                    Some("Add items with label: and optional due:.".into()),
                ));
            }
        }

        Component::Tree { nodes, .. } => {
            if nodes.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.nodes", path),
                    "missing_field",
                    "tree requires at least one node",
                    Some("Add nodes with label: and optional children:.".into()),
                ));
            }
        }

        Component::Venn { sets, overlaps, .. } => {
            if sets.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.sets", path),
                    "structural",
                    "venn requires at least 1 set",
                    Some("Add sets with label:. A single set renders as one circle; two or three enable overlaps and the matrix view.".into()),
                ));
            }
            if sets.len() > 3 {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.sets", path),
                    "structural",
                    format!("venn renders at most 3 sets, found {}", sets.len()),
                    Some("Trim to 3 sets; extras are dropped from the diagram.".into()),
                ));
            }
            for (i, o) in overlaps.iter().enumerate() {
                if let Some(bad) = o.sets.iter().find(|&&idx| idx >= sets.len()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.overlaps[{}].sets", path, i),
                        "structural",
                        format!(
                            "overlap references set index {} but only {} sets exist",
                            bad,
                            sets.len()
                        ),
                        Some("Overlap indices are 0-based positions into sets[].".into()),
                    ));
                }
            }
        }

        Component::Kbd { keys, .. } => {
            if keys.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.keys", path),
                    "missing_field",
                    "kbd requires at least one key",
                    Some("Add keys: [\"Ctrl\", \"C\"] for example.".into()),
                ));
            }
        }

        Component::Breadcrumb { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "breadcrumb requires at least one item",
                    Some("Add items with label: and optional href:.".into()),
                ));
            }
        }

        Component::ButtonGroup { .. } => {
            // An empty button_group is valid - buttons may be conditionally populated.
        }

        Component::DefinitionList { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "definition_list requires at least one item",
                    Some("Add items with term: and definition:.".into()),
                ));
            }
        }

        Component::AvatarGroup { avatars, .. } => {
            if avatars.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.avatars", path),
                    "missing_field",
                    "avatar_group requires at least one avatar",
                    Some("Add avatars with name:.".into()),
                ));
            }
        }

        Component::Meta { fields, .. } => {
            if fields.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.fields", path),
                    "missing_field",
                    "meta requires at least one field",
                    Some("Add fields with key: and value:.".into()),
                ));
            }
        }

        Component::ProgressBar { value, .. } => {
            if *value > 100 {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.value", path),
                    "invalid_value",
                    format!("progress_bar value {} exceeds 100", value),
                    Some("Set value to a number between 0 and 100.".into()),
                ));
            }
        }

        // Components with no extra validation needed beyond serde.
        Component::Header { .. }
        | Component::Markdown { .. }
        | Component::Callout { .. }
        | Component::Code { .. }
        | Component::Image { .. }
        | Component::Badge { .. }
        | Component::Tag { .. }
        | Component::Divider { .. }
        | Component::Status { .. }
        | Component::Blockquote { .. }
        | Component::Avatar { .. }
        | Component::EmptyState { .. }
        | Component::Icon { .. }
        | Component::Embed { .. }
        | Component::Resources { .. }
        | Component::HeroBanner { .. }
        | Component::RoleMap { .. }
        | Component::SplitCompare { .. } => {}

        Component::Sankey { flows, .. } => {
            if flows.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.flows", path),
                    "missing_field",
                    "sankey requires at least one flow",
                    Some("Add flows with source:, target:, and value:.".into()),
                ));
            }
            for (i, f) in flows.iter().enumerate() {
                if f.value <= 0.0 {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.flows[{}].value", path, i),
                        "structural",
                        "sankey flow value must be > 0",
                        None,
                    ));
                }
                if f.source == f.target {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.flows[{}]", path, i),
                        "structural",
                        "sankey flow source and target must differ",
                        None,
                    ));
                }
            }
        }

        Component::Radar { axes, curves, .. } => {
            if axes.len() < 3 {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.axes", path),
                    "structural",
                    "radar requires at least 3 axes",
                    Some("Add at least 3 axis labels.".into()),
                ));
            }
            if curves.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.curves", path),
                    "missing_field",
                    "radar requires at least one curve",
                    Some("Add curves with label: and values: [].".into()),
                ));
            }
            for (i, c) in curves.iter().enumerate() {
                if c.values.len() != axes.len() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.curves[{}].values", path, i),
                        "structural",
                        format!(
                            "curve values length ({}) must match axes count ({})",
                            c.values.len(),
                            axes.len()
                        ),
                        None,
                    ));
                }
            }
        }

        Component::Quadrant {
            quadrants, points, ..
        } => {
            if quadrants.len() != 4 {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.quadrants", path),
                    "structural",
                    format!(
                        "quadrant requires exactly 4 labels, got {}",
                        quadrants.len()
                    ),
                    Some("Provide 4 labels: Q1 (top-right), Q2 (top-left), Q3 (bottom-left), Q4 (bottom-right).".into()),
                ));
            }
            if points.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.points", path),
                    "missing_field",
                    "quadrant requires at least one point",
                    Some("Add points with label:, x: (0-1), y: (0-1).".into()),
                ));
            }
        }

        Component::Architecture {
            nodes, connections, ..
        } => {
            if nodes.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.nodes", path),
                    "missing_field",
                    "architecture requires at least one node",
                    Some("Add nodes with id: and label:.".into()),
                ));
            }
            let ids: Vec<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
            for (i, c) in connections.iter().enumerate() {
                if !ids.contains(&c.from.as_str()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.connections[{}].from", path, i),
                        "structural",
                        format!("connection references unknown node id {:?}", c.from),
                        None,
                    ));
                }
                if !ids.contains(&c.to.as_str()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.connections[{}].to", path, i),
                        "structural",
                        format!("connection references unknown node id {:?}", c.to),
                        None,
                    ));
                }
                if c.from == c.to {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.connections[{}]", path, i),
                        "structural",
                        "connection from and to must differ",
                        None,
                    ));
                }
            }
        }
        Component::Pipeline {
            inputs,
            stages,
            outputs,
            ..
        } => {
            if stages.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.stages", path),
                    "missing_field",
                    "pipeline requires at least one stage",
                    Some("Add stages with label: and capabilities:.".into()),
                ));
            }
            if inputs.is_empty() && outputs.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    path.to_string(),
                    "structural",
                    "pipeline needs at least one input or output",
                    None,
                ));
            }
        }
        Component::Graph {
            nodes,
            edges,
            groups,
            ..
        } => {
            if nodes.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.nodes", path),
                    "missing_field",
                    "graph requires at least one node",
                    Some("Add nodes with id: and label:.".into()),
                ));
            }
            let node_ids: std::collections::HashSet<&str> =
                nodes.iter().map(|n| n.id.as_str()).collect();
            for (i, edge) in edges.iter().enumerate() {
                if !node_ids.contains(edge.from.as_str()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.edges[{}].from", path, i),
                        "cross_reference",
                        format!("edge references non-existent node '{}'", edge.from),
                        None,
                    ));
                }
                if !node_ids.contains(edge.to.as_str()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.edges[{}].to", path, i),
                        "cross_reference",
                        format!("edge references non-existent node '{}'", edge.to),
                        None,
                    ));
                }
            }
            for (i, grp) in groups.iter().enumerate() {
                if let Some(parent) = &grp.parent {
                    if !groups.iter().any(|g| g.id == *parent) {
                        errors.push(ValidationError::new(
                            file,
                            format!("{}.groups[{}].parent", path, i),
                            "cross_reference",
                            format!("group parent '{}' not found", parent),
                            None,
                        ));
                    }
                }
            }
        }
        Component::OrgChart { people, .. } => {
            if people.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.people", path),
                    "missing_field",
                    "org_chart requires at least one person",
                    Some("Add people with id:, name:, and optional reports:.".into()),
                ));
            }
        }

        Component::Aside { body, .. } => {
            if body.trim().is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.body", path),
                    "missing_field",
                    "aside requires a non-empty body",
                    Some("Add body: with the aside content.".into()),
                ));
            }
        }

        Component::RuleList { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "rule_list requires at least one item",
                    Some("Add items with label: and body:.".into()),
                ));
            }
            for (i, item) in items.iter().enumerate() {
                if item.label.trim().is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.items[{}].label", path, i),
                        "missing_field",
                        "rule_list item requires a non-empty label",
                        Some("Add label: to this item.".into()),
                    ));
                }
                if item.body.trim().is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.items[{}].body", path, i),
                        "missing_field",
                        "rule_list item requires a non-empty body",
                        Some("Add body: to this item.".into()),
                    ));
                }
            }
        }

        Component::Gauge { items, max, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "gauge requires at least one item",
                    Some("Add items with label: and value:.".into()),
                ));
            }
            if *max <= 0.0 {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.max", path),
                    "invalid_value",
                    format!("gauge max must be > 0, got {}", max),
                    Some("Set max to a positive number.".into()),
                ));
            }
        }

        Component::TierSummary { tiers, .. } => {
            if tiers.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.tiers", path),
                    "missing_field",
                    "tier_summary requires at least one tier",
                    Some("Add tiers with label: and count:.".into()),
                ));
            }
            let mut labels: Vec<String> = Vec::new();
            for (ti, t) in tiers.iter().enumerate() {
                let tp = format!("{}.tiers[{}]", path, ti);
                let k = t.label.trim().to_lowercase();
                if labels.contains(&k) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.label", tp),
                        "invalid_value",
                        format!("tier label '{}' is used twice", t.label),
                        Some("Tier labels must be unique; ?tier= opens by label.".into()),
                    ));
                }
                labels.push(k);
                check_href(file, &format!("{}.href", tp), t.href.as_deref(), errors);
                check_share(file, &format!("{}.share", tp), t.share, errors);
                for (ai, a) in t.accounts.iter().enumerate() {
                    let ap = format!("{}.accounts[{}]", tp, ai);
                    check_href(file, &format!("{}.href", ap), a.href.as_deref(), errors);
                    check_share(file, &format!("{}.share", ap), a.share, errors);
                    if let Some(r) = &a.renewal {
                        check_iso_date(
                            file,
                            &format!("{}.tiers[{}].accounts[{}].renewal", path, ti, ai),
                            r,
                            errors,
                        );
                    }
                }
            }
        }

        Component::HealthBreakdown { items, .. } => {
            if items.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.items", path),
                    "missing_field",
                    "health_breakdown requires at least one item",
                    Some("Add items with label:, tier: and detail:.".into()),
                ));
            }
            for (i, it) in items.iter().enumerate() {
                check_shade(
                    file,
                    &format!("{}.items[{}].shade", path, i),
                    it.shade,
                    errors,
                );
            }
        }

        Component::CallLog { items, limit, .. } => {
            if *limit == Some(0) {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.limit", path),
                    "invalid_value",
                    "call_log limit must be at least 1",
                    Some("Leave limit out for the default of 5.".into()),
                ));
            }
            for (i, item) in items.iter().enumerate() {
                let d = item.date.trim();
                if !call_date_ok(d) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.items[{}].date", path, i),
                        "format",
                        format!("'{}' is not an ISO date", item.date),
                        Some("Use YYYY-MM-DD, like 2026-11-04.".into()),
                    ));
                }
                if item.title.trim().is_empty() {
                    errors.push(ValidationError::warning(
                        file,
                        format!("{}.items[{}].title", path, i),
                        "missing_field",
                        "call_log item has a blank title",
                        Some("Give each call a short title.".into()),
                    ));
                }
                validate_components(
                    file,
                    &format!("{}.items[{}].components", path, i),
                    &item.components,
                    errors,
                );
            }
        }

        Component::NextSteps {
            steps,
            accounts,
            owners,
            ..
        } => {
            let mut seen: Vec<String> = Vec::new();
            for (i, o) in owners.iter().enumerate() {
                let k = o.trim().to_lowercase();
                if seen.contains(&k) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.owners[{}]", path, i),
                        "invalid_value",
                        format!("owner '{}' is listed twice", o),
                        Some("List each owner once.".into()),
                    ));
                }
                seen.push(k);
            }
            let mut ids: Vec<&str> = Vec::new();
            for (i, a) in accounts.iter().enumerate() {
                if ids.contains(&a.id.as_str()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.accounts[{}].id", path, i),
                        "invalid_value",
                        format!("account id '{}' is used twice", a.id),
                        Some("Give each account a unique id.".into()),
                    ));
                }
                if a.id.is_empty() || a.id.contains(|c: char| c == ',' || c.is_whitespace()) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.accounts[{}].id", path, i),
                        "invalid_value",
                        format!(
                            "account id '{}' must not be empty or contain commas or spaces",
                            a.id
                        ),
                        Some(
                            "Use a slug like ostra-health; ?account= lists ids with commas.".into(),
                        ),
                    ));
                }
                ids.push(a.id.as_str());
                check_shade(
                    file,
                    &format!("{}.accounts[{}].shade", path, i),
                    a.shade,
                    errors,
                );
                check_href(
                    file,
                    &format!("{}.accounts[{}].href", path, i),
                    a.href.as_deref(),
                    errors,
                );
                check_owner(
                    file,
                    &format!("{}.accounts[{}].owner", path, i),
                    a.owner.as_deref(),
                    &seen,
                    errors,
                );
            }
            for (i, s) in steps.iter().enumerate() {
                if s.account.is_some() && accounts.is_empty() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.steps[{}].account", path, i),
                        "cross_reference",
                        "step names an account but next_steps has no accounts",
                        Some("Add accounts:, or drop account: from the step.".into()),
                    ));
                }
                check_href(
                    file,
                    &format!("{}.steps[{}].href", path, i),
                    s.href.as_deref(),
                    errors,
                );
                check_owner(
                    file,
                    &format!("{}.steps[{}].owner", path, i),
                    s.owner.as_deref(),
                    &seen,
                    errors,
                );
                if let (Some(a), false) = (&s.account, accounts.is_empty()) {
                    if !ids.contains(&a.as_str()) {
                        errors.push(ValidationError::new(
                            file,
                            format!("{}.steps[{}].account", path, i),
                            "cross_reference",
                            format!("step account '{}' matches no accounts id", a),
                            Some(format!("Use one of: {}.", ids.join(", "))),
                        ));
                    }
                }
                if let Some(d) = &s.due {
                    check_iso_date(file, &format!("{}.steps[{}].due", path, i), d, errors);
                }
            }
        }

        Component::JourneyTrack {
            stages,
            detours,
            current,
            touchpoints,
            history,
            start,
            end,
            ..
        } => {
            if stages.is_empty() {
                errors.push(ValidationError::new(
                    file,
                    format!("{}.stages", path),
                    "missing_field",
                    "journey_track requires at least one stage",
                    Some("Add stages with label: and an optional date:.".into()),
                ));
            }
            let mut dates: Vec<(String, &str)> = Vec::new();
            for (k, v) in [("start", start), ("end", end)] {
                if let Some(d) = v {
                    dates.push((format!("{}.{}", path, k), d));
                }
            }
            for (i, s) in stages.iter().enumerate() {
                if let Some(d) = &s.date {
                    dates.push((format!("{}.stages[{}].date", path, i), d));
                }
            }
            for (i, d) in detours.iter().enumerate() {
                for (k, v) in [("from", &d.from), ("to", &d.to)] {
                    if let Some(x) = v {
                        dates.push((format!("{}.detours[{}].{}", path, i, k), x));
                    }
                }
                if d.from.is_none() && d.after.is_none() {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.detours[{}]", path, i),
                        "missing_field",
                        "detour needs from: (dated) or after: (undated)",
                        Some("Give from:/to: ISO dates, or after: <0-based stage index>.".into()),
                    ));
                }
            }
            if let Some(c) = current {
                if let Some(d) = &c.date {
                    dates.push((format!("{}.current.date", path), d));
                }
            }
            for (i, t) in touchpoints.iter().enumerate() {
                if let Some(d) = &t.date {
                    dates.push((format!("{}.touchpoints[{}].date", path, i), d));
                }
            }
            if let Some(h) = history {
                for (i, e) in h.events.iter().enumerate() {
                    dates.push((format!("{}.history.events[{}].date", path, i), &e.date));
                }
                if h.events.len() > 200 {
                    errors.push(ValidationError::warning(
                        file,
                        format!("{}.history.events", path),
                        "shape",
                        format!("journey history has {} events", h.events.len()),
                        Some(
                            "Keep the log under 200 events; trim the oldest cadence notes.".into(),
                        ),
                    ));
                }
            }
            for (p, d) in &dates {
                check_iso_date(file, p, d, errors);
            }
            let has_date = |d: &Option<String>| d.is_some();
            let flags: Vec<bool> = stages
                .iter()
                .map(|x| has_date(&x.date))
                .chain(touchpoints.iter().map(|x| has_date(&x.date)))
                .chain(current.iter().map(|x| has_date(&x.date)))
                .chain(detours.iter().map(|x| has_date(&x.from)))
                .collect();
            if flags.iter().any(|f| *f) && !flags.iter().all(|f| *f) {
                errors.push(ValidationError::warning(
                    file,
                    path,
                    "shape",
                    "journey_track mixes dated and undated elements, so it falls back to even spacing",
                    Some("Date every stage, touchpoint, current and detour from:, or none of them.".into()),
                ));
            }
            let s = start.as_deref().and_then(crate::freshness::parse_iso_date);
            let e = end.as_deref().and_then(crate::freshness::parse_iso_date);
            if let (Some(s), Some(e)) = (s, e) {
                if s > e {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.start", path),
                        "invalid_value",
                        "journey_track start is after end",
                        Some("Swap start: and end:, or drop one.".into()),
                    ));
                }
            }
        }
    }
}

fn check_href(file: &str, path: &str, href: Option<&str>, errors: &mut Vec<ValidationError>) {
    if let Some(h) = href {
        if !crate::types::safe_href_scheme(h) {
            errors.push(ValidationError::new(
                file,
                path,
                "invalid_value",
                format!("href '{}' uses a scheme that is not allowed", h),
                Some("Use http(s), mailto, tel, #anchor, /path or a relative path.".into()),
            ));
        }
    }
}

fn check_share(file: &str, path: &str, share: Option<f64>, errors: &mut Vec<ValidationError>) {
    if let Some(v) = share {
        if !v.is_finite() || !(0.0..=100.0).contains(&v) {
            errors.push(ValidationError::new(
                file,
                path,
                "invalid_value",
                format!("share must be a number from 0 to 100, got {}", v),
                Some("share is a percentage, like 8.4.".into()),
            ));
        }
    }
}

/// When `owners` is set, every owner used must be one of them (case-insensitive).
fn check_owner(
    file: &str,
    path: &str,
    owner: Option<&str>,
    owners: &[String],
    errors: &mut Vec<ValidationError>,
) {
    if let Some(o) = owner {
        if !owners.is_empty() && !owners.contains(&o.trim().to_lowercase()) {
            errors.push(ValidationError::new(
                file,
                path,
                "cross_reference",
                format!("owner '{}' is not in owners", o),
                Some("Add it to owners:, or fix the spelling.".into()),
            ));
        }
    }
}

fn check_shade(file: &str, path: &str, shade: Option<u8>, errors: &mut Vec<ValidationError>) {
    if let Some(n) = shade {
        if !(1..=4).contains(&n) {
            errors.push(ValidationError::new(
                file,
                path,
                "invalid_value",
                format!("shade must be 1-4, got {}", n),
                Some("1 = solid accent, 2 = 62%, 3 = 32%, 4 = hollow.".into()),
            ));
        }
    }
}

/// Strict `YYYY-MM-DD` with a real day for the month (leap years included).
fn call_date_ok(d: &str) -> bool {
    let b = d.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| d[r].parse::<u32>().ok();
    if !d
        .bytes()
        .enumerate()
        .all(|(k, c)| k == 4 || k == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let (Some(y), Some(m), Some(day)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    (1..=max).contains(&day)
}

fn check_iso_date(file: &str, path: &str, value: &str, errors: &mut Vec<ValidationError>) {
    let v = value.trim();
    if crate::freshness::parse_iso_date(v.get(..10).unwrap_or(v)).is_none() || v.len() < 10 {
        errors.push(ValidationError::new(
            file,
            path,
            "format",
            format!("'{}' is not an ISO date", value),
            Some("Use YYYY-MM-DD, like 2026-03-01.".into()),
        ));
    }
}

// ── Freshness validation ──────────────────────────────

fn validate_freshness(
    file: &str,
    path: &str,
    freshness: &crate::types::Freshness,
    errors: &mut Vec<ValidationError>,
) {
    if let Some(updated) = &freshness.updated {
        if crate::freshness::parse_iso_date(updated).is_none() {
            errors.push(ValidationError::new(
                file,
                format!("{}.updated", path),
                "format",
                format!("invalid date {:?} - must be YYYY-MM-DD", updated),
                Some("Use ISO date format: 2026-01-15".into()),
            ));
        }
    }
    if let Some(review_every) = &freshness.review_every {
        if crate::freshness::parse_duration_days(review_every).is_none() {
            errors.push(ValidationError::new(
                file,
                format!("{}.review_every", path),
                "format",
                format!(
                    "invalid duration {:?} - accepts Nd/Nw/Nm/Ny or weekly/monthly/quarterly/yearly",
                    review_every
                ),
                Some("Examples: 30d, 4w, 3m, 1y, weekly, monthly, quarterly, yearly".into()),
            ));
        }
    }
}

// ── Nav cross-reference validation ────────────────────

fn validate_nav_links(
    file: &str,
    path: &str,
    nav: &[crate::types::NavLink],
    known_pages: &HashSet<String>,
    errors: &mut Vec<ValidationError>,
) {
    for (i, link) in nav.iter().enumerate() {
        let link_path = format!("{}[{}]", path, i);
        if let Some(href) = &link.href {
            // Only check local hrefs (not external URLs).
            if !href.starts_with("http://")
                && !href.starts_with("https://")
                && !href.starts_with('#')
                && !href.starts_with("mailto:")
            {
                // Normalize: strip leading slash, ensure .html extension.
                let normalized = normalize_href(href);
                if !known_pages.contains(&normalized) {
                    errors.push(ValidationError::new(
                        file,
                        format!("{}.href", link_path),
                        "cross_reference",
                        format!("nav href {:?} does not match any known page ({})", href, normalized),
                        Some(format!(
                            "Create a page at the matching .yaml path, or fix the href. Known pages: {}",
                            {
                                let mut sorted: Vec<&String> = known_pages.iter().collect();
                                sorted.sort();
                                sorted.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                            }
                        )),
                    ));
                }
            }
        }
        // Recurse into children.
        if let Some(children) = &link.children {
            validate_nav_links(
                file,
                &format!("{}[{}].children", path, i),
                children,
                known_pages,
                errors,
            );
        }
    }
}

/// Normalize an href to a canonical `path/to/page.html` form for matching
/// against `known_pages`. Strips leading `/`, adds `.html` if missing.
fn normalize_href(href: &str) -> String {
    let href = href.trim_start_matches('/');
    if href.ends_with(".html") {
        href.to_string()
    } else if href.ends_with(".yaml") {
        format!("{}.html", href.trim_end_matches(".yaml"))
    } else if href.is_empty() || href.ends_with('/') {
        format!("{}index.html", href)
    } else {
        format!("{}.html", href)
    }
}

// ── Pretty printing ───────────────────────────────────

/// Print validation errors to stderr in a human-readable, colored format.
pub fn print_pretty(errors: &[ValidationError]) {
    if errors.is_empty() {
        eprintln!("\u{2713} No validation errors found.");
        return;
    }
    let n_err = errors.iter().filter(|e| e.is_error()).count();
    let n_warn = errors.len() - n_err;
    if n_err == 0 {
        eprintln!("\u{2713} No validation errors. {} warning(s).", n_warn);
    }
    // Group by file.
    let mut by_file: std::collections::BTreeMap<&str, Vec<&ValidationError>> =
        std::collections::BTreeMap::new();
    for e in errors {
        by_file.entry(&e.file).or_default().push(e);
    }
    for (file, errs) in &by_file {
        let fe = errs.iter().filter(|e| e.is_error()).count();
        let fw = errs.len() - fe;
        let mark = if fe > 0 { "\u{2718}" } else { "\u{26a0}" };
        eprintln!("\n{} {} ({} error(s), {} warning(s))", mark, file, fe, fw);
        for e in errs {
            let tag = if e.is_error() { "error" } else { "warn " };
            eprintln!("    [{}] [{:^16}] {}", tag, e.error_type, e.message);
            if !e.path.is_empty() {
                eprintln!("    {:>18} {}", "at:", e.path);
            }
            if let Some(hint) = &e.suggestion {
                eprintln!("    {:>18} {}", "hint:", hint);
            }
        }
    }
}

// ── Tests ─────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Component, Freshness, Page, Shell};

    fn make_page(shell: Shell, components: Option<Vec<Component>>) -> Page {
        Page {
            title: "Test Page".into(),
            shell,
            eyebrow: None,
            subtitle: None,
            components,
            slides: None,
            unlisted: false,
            texture: None,
            glow: None,
            depth: None,
            motion: false,
            print_flow: None,
            hub: None,
            freshness: None,
            search_terms: Vec::new(),
            owner: None,
            references: Vec::new(),
            personas: Vec::new(),
            archived: false,
            draft: false,
            nav_layout: None,
            nav: None,
            pack: None,
            skill: None,
        }
    }

    fn pack_meta(targets: &[&str]) -> crate::types::PackMeta {
        crate::types::PackMeta {
            targets: targets.iter().map(|s| s.to_string()).collect(),
            hooks: Vec::new(),
        }
    }

    #[test]
    fn pack_with_markdown_passes() {
        let mut page = make_page(
            Shell::Standard,
            Some(vec![Component::Markdown {
                body: "rules".into(),
                scale: None,
                animate: None,
            }]),
        );
        page.pack = Some(pack_meta(&[]));
        assert!(validate_page("p.yaml", &page).is_empty());
    }

    #[test]
    fn pack_with_markdown_in_section_passes() {
        let mut page = make_page(
            Shell::Standard,
            Some(vec![Component::Section {
                heading: Some("Rules".into()),
                eyebrow: None,
                components: vec![Component::Markdown {
                    body: "rules".into(),
                    scale: None,
                    animate: None,
                }],
                align: Default::default(),
                id: None,
                scale: None,
                animate: None,
            }]),
        );
        page.pack = Some(pack_meta(&["claude", "cursor"]));
        assert!(validate_page("p.yaml", &page).is_empty());
    }

    #[test]
    fn pack_without_markdown_fails_structural() {
        let mut page = make_page(Shell::Standard, Some(vec![header_component()]));
        page.pack = Some(pack_meta(&[]));
        let errors = validate_page("p.yaml", &page);
        assert!(errors
            .iter()
            .any(|e| e.error_type == "structural" && e.path == "pack"));
    }

    #[test]
    fn pack_with_empty_markdown_fails_structural() {
        let mut page = make_page(
            Shell::Standard,
            Some(vec![Component::Markdown {
                body: "   ".into(),
                scale: None,
                animate: None,
            }]),
        );
        page.pack = Some(pack_meta(&[]));
        let errors = validate_page("p.yaml", &page);
        assert!(errors
            .iter()
            .any(|e| e.error_type == "structural" && e.path == "pack"));
    }

    #[test]
    fn pack_with_unknown_target_fails() {
        let mut page = make_page(
            Shell::Standard,
            Some(vec![Component::Markdown {
                body: "rules".into(),
                scale: None,
                animate: None,
            }]),
        );
        page.pack = Some(pack_meta(&["claude", "notatool"]));
        let errors = validate_page("p.yaml", &page);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].path, "pack.targets[1]");
        assert_eq!(errors[0].error_type, "invalid_value");
    }

    fn header_component() -> Component {
        Component::Header {
            title: "Hello".into(),
            subtitle: None,
            eyebrow: None,
            align: Default::default(),
            id: None,
            scale: None,
            animate: None,
        }
    }

    // ── Valid page passes validation ──────────────────

    #[test]
    fn valid_standard_page_passes() {
        let page = make_page(Shell::Standard, Some(vec![header_component()]));
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors.is_empty(),
            "expected no errors, got: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn valid_deck_page_passes() {
        use crate::types::Slide;
        let page = Page {
            title: "Deck".into(),
            shell: Shell::Deck,
            eyebrow: None,
            subtitle: None,
            components: None,
            slides: Some(vec![Slide {
                label: "Slide 1".into(),
                components: vec![header_component()],
                title: None,
                eyebrow: None,
                subtitle: None,
                align: None,
                valign: None,
                cover: false,
                hide_label: false,
            }]),
            unlisted: false,
            texture: None,
            glow: None,
            depth: None,
            motion: false,
            print_flow: None,
            hub: None,
            freshness: None,
            search_terms: Vec::new(),
            owner: None,
            references: Vec::new(),
            personas: Vec::new(),
            archived: false,
            draft: false,
            nav_layout: None,
            nav: None,
            pack: None,
            skill: None,
        };
        let errors = validate_page("deck.yaml", &page);
        assert!(
            errors.is_empty(),
            "expected no errors, got: {:?}",
            errors.iter().map(|e| &e.message).collect::<Vec<_>>()
        );
    }

    // ── Structural rules enforced ─────────────────────

    #[test]
    fn standard_page_without_components_fails() {
        let page = make_page(Shell::Standard, None);
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors.iter().any(|e| e.error_type == "structural"),
            "expected structural error"
        );
    }

    #[test]
    fn deck_page_without_slides_fails() {
        let page = make_page(Shell::Deck, None);
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.error_type == "structural" && e.path == "slides"),
            "expected structural error on slides"
        );
    }

    // ── Missing required fields caught ────────────────

    #[test]
    fn card_grid_with_empty_cards_fails() {
        use crate::types::CardConnector;
        let page = make_page(
            Shell::Standard,
            Some(vec![Component::CardGrid {
                cards: vec![],
                min_width: None,
                connector: CardConnector::None,
                scale: None,
                animate: None,
            }]),
        );
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.path.contains("cards") && e.error_type == "missing_field"),
            "expected missing_field on cards"
        );
    }

    #[test]
    fn table_requires_columns_and_rows() {
        let page = make_page(
            Shell::Standard,
            Some(vec![Component::Table {
                columns: vec![],
                rows: vec![],
                filterable: false,
                summary: None,
                scale: None,
                animate: None,
            }]),
        );
        let errors = validate_page("test.yaml", &page);
        assert!(errors.iter().any(|e| e.path.contains("columns")));
        assert!(errors.iter().any(|e| e.path.contains("rows")));
    }

    // ── Component-specific rules ──────────────────────

    #[test]
    fn chart_needs_data_or_series() {
        use crate::types::ChartKind;
        let page = make_page(
            Shell::Standard,
            Some(vec![Component::Chart {
                kind: ChartKind::Bar,
                title: None,
                height: None,
                x_label: None,
                y_label: None,
                orientation: Default::default(),
                data: None,
                series: None,
                points: None,
                observations: None,
                bin_edges: None,
                palette: Default::default(),
                scale: None,
                animate: None,
            }]),
        );
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors.iter().any(|e| e.error_type == "missing_field"),
            "expected missing_field for chart without data or series"
        );
    }

    #[test]
    fn chart_cannot_have_both_data_and_series() {
        use crate::types::{ChartKind, ChartPoint, ChartSeries};
        let page = make_page(
            Shell::Standard,
            Some(vec![Component::Chart {
                kind: ChartKind::Bar,
                title: None,
                height: None,
                x_label: None,
                y_label: None,
                orientation: Default::default(),
                data: Some(vec![ChartPoint {
                    label: "A".into(),
                    value: 1.0,
                    color: None,
                }]),
                series: Some(vec![ChartSeries {
                    label: "S".into(),
                    color: None,
                    points: vec![ChartPoint {
                        label: "A".into(),
                        value: 1.0,
                        color: None,
                    }],
                }]),
                points: None,
                observations: None,
                bin_edges: None,
                palette: Default::default(),
                scale: None,
                animate: None,
            }]),
        );
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors.iter().any(|e| e.error_type == "structural"),
            "expected structural error for chart with both data and series"
        );
    }

    #[test]
    fn progress_bar_over_100_fails() {
        let page = make_page(
            Shell::Standard,
            Some(vec![Component::ProgressBar {
                value: 150,
                label: None,
                color: Default::default(),
                detail: None,
                target: None,
                thresholds: std::collections::HashMap::new(),
                tone: Default::default(),
                scale: None,
                animate: None,
            }]),
        );
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors.iter().any(|e| e.error_type == "invalid_value"),
            "expected invalid_value for progress_bar > 100"
        );
    }

    // ── Freshness format validation ───────────────────

    #[test]
    fn freshness_bad_date_fails() {
        let mut page = make_page(Shell::Standard, Some(vec![header_component()]));
        page.freshness = Some(crate::types::FreshnessValue::Full(Freshness {
            updated: Some("not-a-date".into()),
            review_every: None,
            owner: None,
            sources_of_truth: None,
            expires: None,
            refresh: None,
        }));
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.error_type == "format" && e.path.contains("updated")),
            "expected format error on freshness.updated"
        );
    }

    #[test]
    fn freshness_bad_duration_fails() {
        let mut page = make_page(Shell::Standard, Some(vec![header_component()]));
        page.freshness = Some(crate::types::FreshnessValue::Full(Freshness {
            updated: None,
            review_every: Some("once in a while".into()),
            owner: None,
            sources_of_truth: None,
            expires: None,
            refresh: None,
        }));
        let errors = validate_page("test.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.error_type == "format" && e.path.contains("review_every")),
            "expected format error on freshness.review_every"
        );
    }

    #[test]
    fn freshness_valid_values_pass() {
        let mut page = make_page(Shell::Standard, Some(vec![header_component()]));
        page.freshness = Some(crate::types::FreshnessValue::Full(Freshness {
            updated: Some("2026-01-15".into()),
            review_every: Some("quarterly".into()),
            owner: Some("team@example.com".into()),
            sources_of_truth: None,
            expires: None,
            refresh: None,
        }));
        let errors = validate_page("test.yaml", &page);
        assert!(errors.is_empty(), "expected no errors for valid freshness");
    }

    // ── Error JSON format ─────────────────────────────

    #[test]
    fn error_serializes_to_json_correctly() {
        let err = ValidationError {
            file: "foo.yaml".into(),
            path: "components[0].cards".into(),
            error_type: "missing_field".into(),
            message: "needs at least one card".into(),
            suggestion: Some("add a card".into()),
            severity: SEVERITY_ERROR.into(),
        };
        let json = serde_json::to_string(&err).unwrap();
        assert!(json.contains("\"file\":\"foo.yaml\""));
        assert!(json.contains("\"path\":\"components[0].cards\""));
        assert!(json.contains("\"error_type\":\"missing_field\""));
        assert!(json.contains("\"suggestion\":\"add a card\""));
    }

    #[test]
    fn error_without_suggestion_omits_field() {
        let err = ValidationError {
            file: "foo.yaml".into(),
            path: "".into(),
            error_type: "structural".into(),
            message: "something wrong".into(),
            suggestion: None,
            severity: SEVERITY_ERROR.into(),
        };
        let json = serde_json::to_string(&err).unwrap();
        assert!(!json.contains("suggestion"));
    }

    // ── Nav href normalization ────────────────────────

    #[test]
    fn normalize_href_various_forms() {
        assert_eq!(normalize_href("index.html"), "index.html");
        assert_eq!(normalize_href("/index.html"), "index.html");
        assert_eq!(normalize_href("foo/bar"), "foo/bar.html");
        assert_eq!(normalize_href("foo/bar.yaml"), "foo/bar.html");
        assert_eq!(normalize_href(""), "index.html");
        assert_eq!(normalize_href("/"), "index.html");
    }

    // ── skill page validation ────────────────────────────

    const GOOD_AGL: &str = "```agl\nspec Demo {\n  in: none: str\n  out: done: bool\n  description: \"demo\"\n\n  flow {\n    state START -> call(Bash, \"echo hi\") -> next\n    state FINISH -> evaluate(result vs expectation) -> TERMINATE(\"done\")\n  }\n}\n```";

    fn skill_page(body: &str) -> Page {
        let mut page = make_page(
            Shell::Document,
            Some(vec![Component::Markdown {
                body: body.into(),
                scale: None,
                animate: None,
            }]),
        );
        page.skill = Some(crate::types::SkillMeta {
            trigger: Some("demo".into()),
            requires: Vec::new(),
        });
        page
    }

    #[test]
    fn skill_page_with_valid_agl_fence_passes() {
        let page = skill_page(&format!("Steps first.\n\n{GOOD_AGL}"));
        let errors = validate_page("skill.yaml", &page);
        assert!(errors.is_empty(), "unexpected: {errors:?}");
    }

    #[test]
    fn skill_page_without_markdown_errors() {
        let mut page = make_page(Shell::Document, Some(vec![]));
        page.skill = Some(crate::types::SkillMeta {
            trigger: None,
            requires: Vec::new(),
        });
        let errors = validate_page("skill.yaml", &page);
        assert!(errors
            .iter()
            .any(|e| e.error_type == "skill" && e.message.contains("markdown")));
    }

    #[test]
    fn skill_page_with_broken_agl_graph_errors() {
        // ORPHAN is unreachable - the analyzer must block the save.
        let body = "```agl\nspec Demo {\n  in: none: str\n  out: done: bool\n  description: \"demo\"\n\n  flow {\n    state START -> call(Bash, \"echo hi\") -> TERMINATE(\"done\")\n    state ORPHAN -> call(Bash, \"echo lost\") -> TERMINATE(\"lost\")\n  }\n}\n```";
        let page = skill_page(body);
        let errors = validate_page("skill.yaml", &page);
        assert!(
            errors.iter().any(|e| e.error_type == "skill"),
            "expected analyzer error: {errors:?}"
        );
    }

    #[test]
    fn skill_page_with_parse_error_errors() {
        let page = skill_page("```agl\nthis is not agl\n```");
        let errors = validate_page("skill.yaml", &page);
        assert!(errors.iter().any(|e| e.message.contains("parse error")));
    }

    #[test]
    fn skill_page_with_imports_errors() {
        let body = "```agl\nimport \"shared\"\nspec Demo {\n  in: none: str\n  out: done: bool\n  description: \"demo\"\n\n  flow {\n    state START -> call(Bash, \"echo hi\") -> TERMINATE(\"done\")\n  }\n}\n```";
        let page = skill_page(body);
        let errors = validate_page("skill.yaml", &page);
        assert!(errors.iter().any(|e| e.message.contains("self-contained")));
    }

    #[test]
    fn non_skill_page_ignores_agl_fences() {
        let page = make_page(
            Shell::Document,
            Some(vec![Component::Markdown {
                body: "```agl\nbroken\n```".into(),
                scale: None,
                animate: None,
            }]),
        );
        let errors = validate_page("plain.yaml", &page);
        assert!(errors.is_empty(), "unexpected: {errors:?}");
    }

    fn page_from_yaml(yaml: &str) -> Page {
        serde_yaml::from_str(yaml).expect("yaml parses")
    }

    #[test]
    fn grid_overlapping_children_error() {
        let page = page_from_yaml(
            "title: G\nshell: standard\ncomponents:\n  - type: grid\n    columns: 2\n    children:\n      - col: 1\n        row: 1\n        colspan: 2\n        component: { type: markdown, body: a }\n      - col: 2\n        row: 1\n        component: { type: markdown, body: b }\n",
        );
        let errors = validate_page("g.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.error_type == "structural" && e.message.contains("overlaps")),
            "expected overlap error, got {errors:?}"
        );
    }

    #[test]
    fn grid_child_outside_columns_error() {
        let page = page_from_yaml(
            "title: G\nshell: standard\ncomponents:\n  - type: grid\n    columns: 2\n    children:\n      - col: 2\n        colspan: 2\n        component: { type: markdown, body: a }\n",
        );
        let errors = validate_page("g.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.path.ends_with(".col") && e.error_type == "invalid_value"),
            "expected out-of-bounds error, got {errors:?}"
        );
    }

    #[test]
    fn grid_auto_flow_children_pass() {
        let page = page_from_yaml(
            "title: G\nshell: standard\ncomponents:\n  - type: grid\n    columns: 4\n    children:\n      - component: { type: box, title: A, body: a }\n      - component: { type: box, title: B, body: b }\n      - component: { type: box, title: C, body: c }\n",
        );
        let errors = validate_page("g.yaml", &page);
        assert!(errors.is_empty(), "unexpected: {errors:?}");
    }

    #[test]
    fn box_without_body_or_children_error() {
        let page = page_from_yaml(
            "title: B\nshell: standard\ncomponents:\n  - type: box\n    title: Empty\n",
        );
        let errors = validate_page("b.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("box needs a body")),
            "expected empty-box error, got {errors:?}"
        );
    }

    #[test]
    fn box_with_nested_grid_passes_and_bad_hex_errors() {
        let page = page_from_yaml(
            "title: B\nshell: standard\ncomponents:\n  - type: box\n    title: Band\n    hex: purple\n    components:\n      - type: grid\n        columns: 2\n        children:\n          - component: { type: box, title: A, body: a }\n          - component: { type: box, title: B, body: b }\n",
        );
        let errors = validate_page("b.yaml", &page);
        assert_eq!(errors.len(), 1, "only the hex error expected: {errors:?}");
        assert!(errors[0].path.ends_with(".hex"));
    }

    #[test]
    fn sequence_unknown_ids_error_and_known_ids_pass() {
        let page = page_from_yaml(
            "title: S\nshell: standard\ncomponents:\n  - type: grid\n    id: g\n    columns: 2\n    children:\n      - component: { type: box, id: a, title: A, body: a }\n      - component: { type: box, id: b, title: B, body: b }\n  - type: sequence\n    target: g\n    steps:\n      - highlight: [a]\n      - highlight: [b, nope]\n",
        );
        let errors = validate_page("s.yaml", &page);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].path.ends_with(".steps[1].highlight[1]"));
        assert_eq!(errors[0].error_type, "cross_reference");

        let page = page_from_yaml(
            "title: S\nshell: standard\ncomponents:\n  - type: box\n    id: only\n    title: X\n    body: y\n  - type: sequence\n    target: missing\n    steps:\n      - highlight: [only]\n",
        );
        let errors = validate_page("s.yaml", &page);
        assert!(
            errors.iter().any(|e| e.path.ends_with(".target")),
            "{errors:?}"
        );
    }

    #[test]
    fn journey_track_rejects_bad_dates_and_reversed_range() {
        let page = page_from_yaml(
            "title: J\nshell: standard\ncomponents:\n  - type: journey_track\n    start: 2026-12-01\n    end: 2026-01-01\n    stages:\n      - { label: Onboarding, date: 2026-13-40 }\n    detours:\n      - { label: Save }\n",
        );
        let errors = validate_page("j.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.path.ends_with(".stages[0].date") && e.error_type == "format"),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.path.ends_with(".start") && e.error_type == "invalid_value"),
            "{errors:?}"
        );
        assert!(
            errors.iter().any(|e| e.path.ends_with(".detours[0]")),
            "{errors:?}"
        );

        let page = page_from_yaml(
            "title: J\nshell: standard\ncomponents:\n  - type: journey_track\n    stages: []\n",
        );
        let errors = validate_page("j.yaml", &page);
        assert!(
            errors.iter().any(|e| e.path.ends_with(".stages")),
            "{errors:?}"
        );
    }

    #[test]
    fn tier_summary_needs_tiers_and_iso_renewals() {
        let page = page_from_yaml(
            "title: T\nshell: standard\ncomponents:\n  - type: tier_summary\n    tiers:\n      - label: Good\n        count: 3\n        accounts:\n          - { name: A, renewal: soon }\n",
        );
        let errors = validate_page("t.yaml", &page);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].path.ends_with(".accounts[0].renewal"));

        let page = page_from_yaml(
            "title: T\nshell: standard\ncomponents:\n  - type: tier_summary\n    tiers: []\n",
        );
        assert!(!validate_page("t.yaml", &page).is_empty());
    }

    #[test]
    fn next_steps_checks_account_refs_owners_and_history_dates() {
        let page = page_from_yaml(
            "title: N\nshell: standard\ncomponents:\n  - type: next_steps\n    owners: [Tyler, tyler]\n    accounts:\n      - { id: a, name: A }\n    steps:\n      - { label: X, account: b, due: soon }\n",
        );
        let errors = validate_page("n.yaml", &page);
        assert!(
            errors.iter().any(|e| e.path.ends_with(".owners[1]")),
            "{errors:?}"
        );
        assert!(errors.iter().any(|e| e.path.ends_with(".steps[0].account") && e.error_type == "cross_reference"), "{errors:?}");
        assert!(
            errors.iter().any(|e| e.path.ends_with(".steps[0].due")),
            "{errors:?}"
        );

        let page = page_from_yaml(
            "title: J\nshell: standard\ncomponents:\n  - type: journey_track\n    stages:\n      - { label: A }\n    history:\n      events:\n        - { date: last week, label: X }\n",
        );
        let errors = validate_page("j.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.path.ends_with(".history.events[0].date")),
            "{errors:?}"
        );
    }

    #[test]
    fn hud_review_rules_reject_bad_hrefs_shares_ids_and_owners() {
        let page = page_from_yaml(
            "title: T\nshell: standard\ncomponents:\n  - type: tier_summary\n    tiers:\n      - { label: A, count: 1, share: 140, href: \"javascript:x\" }\n      - { label: a, count: 2, share: .nan, accounts: [{ name: N, href: \"data:text/html,x\" }] }\n",
        );
        let errors = validate_page("t.yaml", &page);
        for want in [
            ".tiers[0].href",
            ".tiers[0].share",
            ".tiers[1].label",
            ".tiers[1].share",
            ".tiers[1].accounts[0].href",
        ] {
            assert!(
                errors.iter().any(|e| e.path.ends_with(want)),
                "{want}: {errors:?}"
            );
        }
        let page = page_from_yaml(
            "title: N\nshell: standard\ncomponents:\n  - type: next_steps\n    owners: [Tyler]\n    accounts:\n      - { id: \"a b\", name: A, owner: Will }\n    steps:\n      - { label: X, account: \"a b\", owner: Sam, href: \"vbscript:x\" }\n  - type: next_steps\n    steps:\n      - { label: Y, account: zed }\n",
        );
        let errors = validate_page("n.yaml", &page);
        for want in [
            ".accounts[0].id",
            ".accounts[0].owner",
            ".steps[0].owner",
            ".steps[0].href",
            "components[1].steps[0].account",
        ] {
            assert!(
                errors.iter().any(|e| e.path.ends_with(want)),
                "{want}: {errors:?}"
            );
        }
        let page = page_from_yaml(
            "title: J\nshell: standard\ncomponents:\n  - type: journey_track\n    stages:\n      - { label: A, date: 2026-01-01 }\n      - { label: B }\n",
        );
        let errors = validate_page("j.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| !e.is_error() && e.message.contains("mixes dated")),
            "{errors:?}"
        );
        assert!(crate::types::safe_href_scheme("https://x.dev/a:b"));
        assert!(crate::types::safe_href_scheme("../page.html?x=1:2"));
        assert!(!crate::types::safe_href_scheme(" JavaScript:alert(1)"));
    }

    #[test]
    fn grid_nesting_past_three_levels_error() {
        let inner = "{ type: markdown, body: x }";
        let mut yaml = inner.to_string();
        for _ in 0..4 {
            yaml = format!("{{ type: grid, columns: 1, children: [ {{ component: {yaml} }} ] }}");
        }
        let page = page_from_yaml(&format!(
            "title: G\nshell: standard\ncomponents:\n  - {yaml}\n"
        ));
        let errors = validate_page("g.yaml", &page);
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("nest") && e.message.contains("max is 3")),
            "expected depth error, got {errors:?}"
        );
    }

    #[test]
    fn hash_in_plain_scalar_warns() {
        let yaml = "title: T\nshell: standard\ncomponents:\n  - type: steps\n    items:\n      - title: Slack\n        detail: Route findings to #security-alerts\n      - title: ok\n        detail: plain  # a note\n      - title: \"quoted #fine\"\n  - type: markdown\n    body: |\n      see #channel here\n";
        let w = check_hash_truncation("t.yaml", yaml);
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(w[0].path, "line 7");
        assert!(!w[0].is_error());
    }

    #[test]
    fn hash_after_dangling_word_warns() {
        let w = check_hash_truncation("t.yaml", "title: Send it to # ops\n");
        assert_eq!(w.len(), 1, "{w:?}");
    }

    #[test]
    fn deck_slide_without_title_warns() {
        let page: Page = serde_yaml::from_str(
            "title: D\nshell: deck\nslides:\n  - label: A\n    components:\n      - { type: markdown, body: x }\n  - label: B\n    title: Has one\n    components:\n      - { type: markdown, body: y }\n",
        )
        .unwrap();
        let errs = validate_page("d.yaml", &page);
        let w: Vec<_> = errs
            .iter()
            .filter(|e| e.message.contains("has no title"))
            .collect();
        assert_eq!(w.len(), 1, "{errs:?}");
        assert_eq!(w[0].path, "slides[0]");
    }
}
