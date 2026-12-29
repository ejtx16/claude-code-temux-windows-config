//! trio - four Claude Code panes, with workflows between them.
//!
//!   +--------------------+--------------------+
//!   | 0 TEST   default   | 1 PLAN   default   |  Every pane is normal Claude Code,
//!   +--------------------+--------------------+  with your own default model.
//!   | 2 CODE   medium    | 3 DOCS   low       |
//!   +--------------------+--------------------+
//!
//! In any pane (they are in the / menu too):
//!   /t:feature add dark mode    run a saved workflow across the panes
//!   /t:go                       build the plan agreed in this pane
//!   /t:code use option B        hand this conversation's context to another pane
//!   /t:merge  /t:next  /t:stop  /t:quit  /t:help
//!
//! In a terminal (`t` in shell.zsh passes these on):
//!   trio                      start (or re-attach) in the current project
//!   trio worktrees on|off     separate folder per pane, or one shared folder
//!   trio new <name>           create your own workflow
//!   trio stop | check | clean
//!
//! There is no background process. Claude Code runs this program as a hook when
//! you submit a prompt and when a turn ends, and to draw the line under the input
//! box. State is in .git/trio/.
//!
//! Needs git 2.31+, tmux 3.2+ and Claude Code.

use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};
use std::time::Duration;
use std::{env, fs, thread};

use serde_json::{json, Value};

const IGNORE: &str = ".trio-ignore"; // git excludes used only inside the worktrees
const NOTE: &str = ".trio/note.md"; // what a model leaves for the next one
const CONTEXT: &str = ".trio/context.md"; // the request plus every note so far
const MAX_FIXES: usize = 2; // failed test rounds before a workflow stops and asks you
const MAX_NOTE: usize = 8000; // characters of each note that are passed on

/// Colors. Ariake Dark comes from the VS Code port by a-wart of pathtrk's Atom theme (MIT).
/// TRIO_THEME picks one: ariake (default), raiju, or off to keep your own colors.
mod theme {
    pub struct Theme {
        pub name: &'static str,
        pub title: &'static str,
        pub bg: &'static str,
        pub shade: &'static str, // panes you are not in, and the status bar
        pub line: &'static str,
        pub text: &'static str,
        pub dim: &'static str,
        pub accent: &'static str,
        pub good: &'static str,
        pub warn: &'static str,
        pub bad: &'static str,
        pub roles: [&'static str; 4], // test, plan, code, docs
        swap: &'static [(&'static str, &'static str)], // changes to CLAUDE below
    }

    pub const ARIAKE: Theme = Theme {
        name: "ariake", title: "Ariake Dark",
        bg: "#1f212a", shade: "#1c1f26", line: "#313343", text: "#b9bed5", dim: "#7d839b", accent: "#7e7edd",
        good: "#9aefea", warn: "#dda2f6", bad: "#e05252",
        roles: ["#9aefea", "#a571f4", "#93ddfb", "#dda2f6"],
        swap: &[],
    };

    /// A deeper navy: backgrounds and accents taken from a screenshot of VS Code.
    pub const RAIJU: Theme = Theme {
        name: "raiju", title: "Raiju",
        bg: "#171e2b", shade: "#0a101e", line: "#283247", text: "#d2def9", dim: "#7d8bbc", accent: "#9f8bf3",
        good: "#82c5f3", warn: "#feebb1", bad: "#e05252",
        roles: ["#82c5f3", "#9f8bf3", "#83aae1", "#feebb1"],
        swap: &[
            ("#a571f4", "#9f8bf3"), ("#dda2f6", "#feebb1"), ("#9aefea", "#82c5f3"), ("#93ddfb", "#83aae1"), ("#7e7edd", "#758ee5"),
            ("#b9bed5", "#d2def9"), ("#7d839b", "#7d8bbc"), ("#555c77", "#495372"), ("#1f212a", "#171e2b"), ("#1c1f26", "#0a101e"),
            ("#313343", "#283247"), ("#3a3d50", "#33405a"), ("#2a2d37", "#1e2739"),
        ],
    };

    const CLAUDE: &str = r##"{
  "name": "NAME (trio)",
  "base": "dark",
  "overrides": {
    "claude": "#a571f4", "claudeShimmer": "#dda2f6",
    "text": "#b9bed5", "inverseText": "#1f212a", "inactive": "#7d839b", "inactiveShimmer": "#b9bed5", "subtle": "#555c77",
    "suggestion": "#93ddfb", "permission": "#85b1e0", "permissionShimmer": "#93ddfb", "remember": "#7e7edd",
    "success": "#9aefea", "error": "#e05252", "warning": "#dda2f6", "warningShimmer": "#f5faff", "merged": "#a571f4",
    "promptBorder": "#7e7edd", "promptBorderShimmer": "#a571f4", "planMode": "#93ddfb", "autoAccept": "#a571f4",
    "bashBorder": "#dda2f6", "ide": "#4d8acb", "fastMode": "#9aefea",
    "diffAdded": "#23403f", "diffRemoved": "#47262f", "diffAddedDimmed": "#22302f", "diffRemovedDimmed": "#33252b",
    "diffAddedWord": "#2f6461", "diffRemovedWord": "#7a3440",
    "userMessageBackground": "#313343", "userMessageBackgroundHover": "#3a3d50", "bashMessageBackgroundColor": "#2a2d37",
    "memoryBackgroundColor": "#2a2d37", "selectionBg": "#4f5b66", "composerSidebarBackground": "#1c1f26",
    "rate_limit_fill": "#7e7edd", "rate_limit_empty": "#313343", "briefLabelYou": "#93ddfb", "briefLabelClaude": "#a571f4"
  }
}
"##;

    impl Theme {
        /// The Claude Code theme file, in this palette.
        pub fn claude(&self) -> String {
            let start = CLAUDE.replace("NAME", self.title);
            self.swap.iter().fold(start, |text, (from, to)| text.replace(from, to))
        }
    }

    pub fn current() -> Option<&'static Theme> {
        match std::env::var("TRIO_THEME").as_deref() {
            Ok("off") => None,
            Ok("raiju") => Some(&RAIJU),
            _ => Some(&ARIAKE),
        }
    }

    /// Text in a color, for the terminal.
    pub fn paint(hex: &str, text: &str) -> String {
        let part = |at: usize| hex.get(at..at + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(200);
        format!("\x1b[38;2;{};{};{}m{text}\x1b[0m", part(1), part(3), part(5))
    }
}

/// Built-in workflows. A file with the same name in .claude/trio/ replaces one.
const WORKFLOWS: [(&str, &str); 3] = [
    ("feature", "# Plan, build, test and document something new
plan: Write a short spec and numbered steps for: {input}. Settle open questions with me first. Put the full spec in your note.
code: Build it by following the spec in the notes. Run the tests.
test: Test the result end to end against the spec. Add end-to-end tests where useful.
docs: Update the docs to match what was built.
"),
    ("bugfix", "# Reproduce a bug, fix it, and prove the fix
plan: Find the root cause of: {input}. Reproduce it if you can. Put the cause, the evidence and the smallest safe fix in your note.
code: Fix it as described in the notes, and add a test that fails without the fix.
test: Check that the bug is gone and nothing nearby broke.
"),
    ("chore", "# Mechanical work, then a check
docs: Do this mechanical task without changing behaviour: {input}
test: Run the tests and check that behaviour has not changed.
"),
];

/// Commands that are not workflows, with what the / menu says about them.
const CONTROLS: [(&str, &str); 6] = [
    ("go", "Build the plan agreed in this pane: code, test, docs"),
    ("merge", "Bring all four branches into yours"),
    ("next", "Carry on with a paused workflow"),
    ("stop", "End the running workflow and keep finished work"),
    ("quit", "Close all four panes and keep the work"),
    ("help", "List workflows and commands"),
];

const TEMPLATE: &str = "# What this workflow does, in one line
plan: Plan this: {input}
code: Build it from the notes.
test: Test the result.
docs: Update the docs.
";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Test,
    Plan,
    Code,
    Docs,
}

const ROLES: [Role; 4] = [Role::Test, Role::Plan, Role::Code, Role::Docs];

/// Name, model, effort ("" = your Claude Code default). Override with, for example,
/// TRIO_CODE_MODEL and TRIO_CODE_EFFORT.
const SETUP: [(&str, &str, &str); 4] = [
    ("test", "", ""),
    ("plan", "", ""),
    ("code", "", "medium"),
    ("docs", "", "low"),
];

/// A model picked for each job, used when TRIO_MODELS=roles.
const BY_ROLE: [(&str, &str, &str); 4] = [
    ("test", "claude-opus-5-5", ""),
    ("plan", "claude-opus-5-6", "medium"),
    ("code", "claude-sonnet-5-6", "medium"),
    ("docs", "claude-haiku-5-5", "high"),
];

impl Role {
    fn name(self) -> &'static str {
        SETUP[self as usize].0
    }

    fn setup(self) -> (&'static str, &'static str, &'static str) {
        let by_role = env::var("TRIO_MODELS").as_deref() == Ok("roles");
        if by_role { BY_ROLE[self as usize] } else { SETUP[self as usize] }
    }

    fn setting(self, what: &str, default: &str) -> String {
        env::var(format!("TRIO_{}_{what}", self.name().to_uppercase())).unwrap_or_else(|_| default.into())
    }

    fn model(self) -> String {
        self.setting("MODEL", self.setup().1)
    }

    fn effort(self) -> String {
        self.setting("EFFORT", self.setup().2)
    }

    fn branch(self) -> String {
        format!("trio/{}", self.name())
    }

    /// What a hand-off to this pane does when you don't give it a task.
    fn usual(self) -> &'static str {
        match self {
            Role::Test => "Test the work described in the notes end to end. Add end-to-end tests where useful.",
            Role::Plan => "",
            Role::Code => "Build what the notes describe. Run the tests.",
            Role::Docs => "Update the docs to match the work described in the notes.",
        }
    }

    fn from(name: &str) -> Option<Role> {
        ROLES.into_iter().find(|r| r.name() == name)
    }
}

// ---------------------------------------------------------------- commands

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| format!("cannot run {cmd}: {e}"))?;
    let text = |b: &[u8]| String::from_utf8_lossy(b).trim_end().to_string();
    match (out.status.success(), text(&out.stderr)) {
        (true, _) => Ok(text(&out.stdout)),
        (false, e) if e.is_empty() => Err(text(&out.stdout)), // git merge reports conflicts on stdout
        (false, e) => Err(e),
    }
}

fn tmux(args: &[&str]) -> Result<String, String> {
    run("tmux", args)
}

fn git(dir: &str, args: &[&str]) -> Result<String, String> {
    // In a trio worktree, don't count the skills copied in by sync_claude().
    let parent = Path::new(dir).parent().unwrap_or(Path::new("/")).to_string_lossy();
    let skip = format!("core.excludesFile={parent}/{IGNORE}");
    if Path::new(&format!("{parent}/{IGNORE}")).exists() {
        return run("git", &[&["-C", dir, "-c", &skip], args].concat());
    }
    run("git", &[&["-C", dir], args].concat())
}

// ---------------------------------------------------------------- project

struct Project {
    root: String,
    worktrees: bool,
}

impl Project {
    fn at(root: String) -> Project {
        let on = git(&root, &["config", "--type=bool", "trio.worktrees"]);
        Project { worktrees: on.as_deref() != Ok("false"), root }
    }

    fn here() -> Result<Project, String> {
        let root = env::var("TRIO_ROOT").or_else(|_| run("git", &["rev-parse", "--show-toplevel"]));
        Ok(Project::at(root.map_err(|_| "run this inside a git repository (git init, then make a first commit)")?))
    }

    /// The folder a role works in.
    fn dir(&self, role: Role) -> String {
        if self.worktrees { tree(&self.root, role) } else { self.root.clone() }
    }

    fn session(&self) -> String {
        session_name(&self.root)
    }

    fn running(&self) -> bool {
        tmux(&["has-session", "-t", &format!("={}", self.session())]).is_ok()
    }

    /// .git/trio/, shared by every worktree and never committed.
    fn state_dir(&self) -> Result<String, String> {
        let dir = git(&self.root, &["rev-parse", "--path-format=absolute", "--git-common-dir"])? + "/trio";
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }

    fn need_committed(&self, role: Role) -> Result<(), String> {
        if !self.worktrees || git(&self.dir(role), &["status", "--porcelain"])?.is_empty() {
            return Ok(());
        }
        Err(format!("{} has uncommitted work. Ask the {} pane to commit it first", role.branch(), role.name()))
    }
}

fn home(root: &str) -> String {
    format!("{root}-trio")
}

fn tree(root: &str, role: Role) -> String {
    format!("{}/{}", home(root), role.name())
}

fn session_name(root: &str) -> String {
    let base: String = root.rsplit('/').next().unwrap_or("").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    // FNV-1a, so two projects with the same folder name don't collide.
    let hash = root.bytes().fold(0x811c9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x01000193));
    format!("trio-{base}-{hash:08x}")
}

/// Creates the role's worktree, or reuses it with whatever work it holds.
fn ensure_tree(root: &str, role: Role) -> Result<(), String> {
    let (dir, branch) = (tree(root, role), role.branch());
    if Path::new(&dir).join(".git").exists() {
        return Ok(());
    }
    git(root, &["worktree", "prune"])?;
    if git(root, &["rev-parse", "--verify", "-q", &format!("refs/heads/{branch}")]).is_ok() {
        git(root, &["worktree", "add", &dir, &branch])?;
    } else {
        git(root, &["worktree", "add", "-b", &branch, &dir, "HEAD"])?;
    }
    // Git doesn't carry untracked files such as .env across. Copy the ones the
    // project opts in to, listed in .worktreeinclude with .gitignore syntax.
    if Path::new(root).join(".worktreeinclude").exists() {
        for f in git(root, &["ls-files", "-z", "-oi", "--exclude-from=.worktreeinclude"])?.split('\0').filter(|f| !f.is_empty()) {
            let to = Path::new(&dir).join(f);
            fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::copy(Path::new(root).join(f), &to).map_err(|e| format!("copying {f}: {e}"))?;
        }
    }
    Ok(())
}

/// The parts of .claude/ a pane needs. settings.local.json is left out because
/// Claude Code already reads the main folder's copy from inside a worktree.
const CLAUDE_PARTS: &[&str] =
    &[".claude/skills", ".claude/commands", ".claude/agents", ".claude/rules", ".claude/hooks", ".claude/settings.json"];

fn copy_any(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    if from.is_symlink() {
        return match fs::canonicalize(from) {
            Ok(target) => std::os::unix::fs::symlink(target, to),
            Err(_) => Ok(()), // a broken link has nothing to carry over
        };
    }
    if !from.is_dir() {
        return fs::copy(from, to).map(|_| ());
    }
    for entry in fs::read_dir(from)? {
        let name = entry?.file_name();
        if name != ".git" {
            copy_any(&from.join(&name), &to.join(&name))?;
        }
    }
    Ok(())
}

fn remove_any(path: &Path) {
    let _ = if path.is_dir() && !path.is_symlink() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}

/// Skills you haven't committed (new, ignored, cloned or symlinked) don't exist in
/// a worktree. Copies them into every pane on each start, hidden from git there so
/// no session commits them.
fn sync_claude(root: &str) -> Result<(), String> {
    let list = home(root) + "/.trio-skills";
    for old in fs::read_to_string(&list).unwrap_or_default().lines() {
        for role in ROLES {
            let dir = tree(root, role);
            if git(&dir, &["ls-files", "--", old])?.is_empty() {
                let old = Path::new(&dir).join(old);
                remove_any(&old);
                // Drop folders this left empty; remove_dir stops at the first that isn't.
                for up in old.ancestors().skip(1).take_while(|p| *p != Path::new(&dir)) {
                    if fs::remove_dir(up).is_err() {
                        break;
                    }
                }
            }
        }
    }
    let found = git(root, &[&["ls-files", "-z", "-o", "--"], CLAUDE_PARTS].concat())?;
    let found: Vec<&str> = found.split('\0').map(|p| p.trim_end_matches('/')).filter(|p| !p.is_empty() && !p.contains('\n')).collect();
    let mine = git(root, &["config", "--type=path", "core.excludesFile"]).unwrap_or_else(|_| {
        let base = env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| env::var("HOME").unwrap_or_default() + "/.config");
        base + "/git/ignore"
    });
    let mut ignore = fs::read_to_string(mine).unwrap_or_default() + "\n";
    for path in &found {
        for role in ROLES {
            let to = Path::new(&tree(root, role)).join(path);
            if fs::symlink_metadata(&to).is_err() {
                copy_any(&Path::new(root).join(path), &to).map_err(|e| format!("copying {path}: {e}"))?;
            }
        }
        ignore.push('/');
        for c in path.chars() {
            if "\\*?[ ".contains(c) {
                ignore.push('\\');
            }
            ignore.push(c);
        }
        ignore.push('\n');
    }
    fs::write(home(root) + "/" + IGNORE, ignore).map_err(|e| e.to_string())?;
    fs::write(list, found.join("\n")).map_err(|e| e.to_string())
}

/// Hides .trio/ from git in every worktree, without touching your .gitignore.
fn ignore_handoffs(root: &str) -> Result<(), String> {
    let path = git(root, &["rev-parse", "--path-format=absolute", "--git-path", "info/exclude"])?;
    let text = fs::read_to_string(&path).unwrap_or_default();
    if text.lines().any(|l| l == ".trio/") {
        return Ok(());
    }
    let _ = fs::create_dir_all(Path::new(&path).parent().unwrap());
    let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    fs::write(&path, format!("{text}{gap}.trio/\n")).map_err(|e| e.to_string())
}

/// Merges `branch` into the checkout at `dir`. A conflict is undone, not left half-done.
fn merge(dir: &str, branch: &str) -> Result<(), String> {
    git(dir, &["merge", "--no-edit", branch]).map(|_| ()).map_err(|e| {
        let _ = git(dir, &["merge", "--abort"]);
        format!("could not merge {branch}, so that merge was undone:\n  {}", e.replace('\n', "\n  "))
    })
}

fn current_branch(root: &str) -> Result<String, String> {
    git(root, &["symbolic-ref", "--short", "HEAD"]).map_err(|_| "check out a branch first".into())
}

/// Brings every pane's commits into your branch, then refreshes the worktrees.
fn merge_back(p: &Project) -> Result<String, String> {
    if !p.worktrees {
        return Err("worktrees are off, so the changes are already in your folder".into());
    }
    let base = current_branch(&p.root)?;
    for role in ROLES {
        p.need_committed(role)?;
    }
    for role in [Role::Plan, Role::Code, Role::Test, Role::Docs] {
        merge(&p.root, &role.branch())?;
    }
    for role in ROLES {
        merge(&p.dir(role), &base)?;
    }
    Ok(format!("all four branches are now in {base}"))
}

/// Refuses if any worktree holds work that isn't in your branch yet.
fn nothing_to_lose(p: &Project) -> Result<(), String> {
    for role in ROLES.into_iter().filter(|r| Path::new(&tree(&p.root, *r)).exists()) {
        if !git(&tree(&p.root, role), &["status", "--porcelain"])?.is_empty() {
            return Err(format!("{} has uncommitted work", role.branch()));
        }
        if git(&p.root, &["merge-base", "--is-ancestor", &role.branch(), "HEAD"]).is_err() {
            return Err(format!("{} has commits you haven't merged. Type /t:merge in a pane first", role.branch()));
        }
    }
    Ok(())
}

fn clean(p: &Project) -> Result<(), String> {
    nothing_to_lose(p)?;
    let _ = tmux(&["kill-session", "-t", &format!("={}", p.session())]);
    for role in ROLES {
        let dir = tree(&p.root, role);
        if Path::new(&dir).exists() {
            git(&dir, &["worktree", "remove", &dir])?;
            git(&p.root, &["branch", "-D", &role.branch()])?; // checked as merged above
        }
    }
    for file in [IGNORE, ".trio-skills"] {
        let _ = fs::remove_file(format!("{}/{file}", home(&p.root)));
    }
    let _ = fs::remove_dir(home(&p.root)); // only if empty
    let _ = fs::remove_dir_all(p.state_dir()?);
    Ok(())
}

fn set_worktrees(p: &Project, on: bool) -> Result<(), String> {
    if on == p.worktrees {
        println!("worktrees are already {}", if on { "on" } else { "off" });
        return Ok(());
    }
    if p.running() {
        return Err("trio is running here. Run trio stop first, then try again".into());
    }
    if !on {
        nothing_to_lose(p)?;
    }
    git(&p.root, &["config", "trio.worktrees", if on { "true" } else { "false" }])?;
    let _ = fs::remove_file(p.state_dir()? + "/state.json"); // a half-done workflow belongs to the old folders
    println!("{}", if on { "worktrees on: each model gets its own folder and branch" } else { "worktrees off: all four models share this folder" });
    Ok(())
}

/// Shows where each pane works, and proves the isolation when worktrees are on.
fn check(p: &Project) -> Result<(), String> {
    println!("worktrees {}", if p.worktrees { "on" } else { "off: all panes share one folder" });
    let panes = tmux(&["list-panes", "-s", "-t", &format!("={}", p.session()), "-F", "#{@trio} #{pane_current_path}"]).unwrap_or_default();
    let common = |dir: &str| git(dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let mut bad = 0;
    for role in ROLES {
        let dir = p.dir(role);
        let real = fs::canonicalize(&dir).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let branch = current_branch(&dir).unwrap_or_default();
        let at = panes.lines().find_map(|l| l.strip_prefix(role.name())?.strip_prefix(' '));
        let problem = if p.worktrees && branch != role.branch() {
            "wrong or missing branch"
        } else if common(&dir) != common(&p.root) {
            "not part of this project"
        } else if at.is_some_and(|d| d != real) {
            "pane is in another folder"
        } else {
            ""
        };
        bad += !problem.is_empty() as u32;
        let state = if !problem.is_empty() { problem } else if at.is_none() { "ok (pane closed)" } else { "ok" };
        println!("{:<5} {:<11} {dir}  {state}", role.name(), branch);
    }
    if bad > 0 { Err(format!("{bad} of 4 panes have a problem")) } else { Ok(()) }
}

// ---------------------------------------------------------------- sending

/// True when the pane is not ready for a prompt: starting up, exited, or showing
/// a dialog (trust, permission, login), where Enter would pick an answer.
fn is_waiting(screen: &str) -> bool {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let tail = &lines[lines.len().saturating_sub(15)..];
    tail.is_empty()
        || tail.iter().any(|l| {
            let numbered = l.split_once('❯').is_some_and(|(_, r)| {
                let r = r.trim_start();
                let digits = r.chars().take_while(char::is_ascii_digit).count();
                digits > 0 && r[digits..].starts_with('.')
            });
            numbered || l.starts_with("[trio]") || l.to_lowercase().contains("esc to cancel") || l.to_lowercase().contains("esc to exit")
        })
}

fn pane_of(p: &Project, role: Role) -> Result<String, String> {
    let list = tmux(&["list-panes", "-s", "-t", &format!("={}", p.session()), "-F", "#{@trio} #{pane_id}"])
        .map_err(|_| "trio is not running here")?;
    list.lines()
        .find_map(|l| l.strip_prefix(role.name())?.strip_prefix(' ').map(String::from))
        .ok_or_else(|| format!("the {} pane is closed", role.name()))
}

/// True when the input box holds text the user is still typing. A dim suggestion
/// is not a draft.
fn has_draft(screen: &str) -> bool {
    let Some((_, line)) = screen.lines().filter_map(|l| l.split_once('❯')).last() else {
        return false;
    };
    let (mut text, mut dim) = (String::new(), false);
    for (i, part) in line.split('\x1b').enumerate() {
        let shown = if i == 0 { part } else {
            let (code, rest) = part.split_once('m').unwrap_or(("", ""));
            dim |= code.trim_start_matches('[').split(';').any(|c| c == "2");
            rest
        };
        text.push_str(shown);
    }
    !dim && !text.trim().is_empty()
}

fn type_line(pane: &str, text: &str, pause: u64) -> Result<(), String> {
    tmux(&["send-keys", "-t", pane, "-l", text])?;
    thread::sleep(Duration::from_millis(300)); // let the TUI take it in
    tmux(&["send-keys", "-t", pane, "Enter"])?;
    thread::sleep(Duration::from_millis(pause));
    Ok(())
}

/// Wakes another pane with one short line. That pane's own prompt hook knows the line
/// and adds the instructions, so they don't arrive as pasted text. `fresh` clears its
/// conversation first; the old one is still there under /resume.
fn wake(p: &Project, role: Role, line: &str, fresh: bool) -> Result<(), String> {
    let (pane, name) = (pane_of(p, role)?, role.name());
    let screen = || tmux(&["capture-pane", "-pJe", "-t", &pane]);
    let plain = || tmux(&["capture-pane", "-pJ", "-t", &pane]);
    let now = plain()?;
    if is_waiting(&now) {
        return Err(format!("the {name} pane is waiting for you to answer something"));
    }
    if now.to_lowercase().contains("esc to interrupt") {
        return Err(format!("the {name} pane is still working"));
    }
    if has_draft(&screen()?) {
        return Err(format!("the {name} pane has text you are still typing"));
    }
    if fresh {
        type_line(&pane, "/clear", 1000)?;
        if is_waiting(&plain()?) {
            return Err(format!("the {name} pane is waiting for you to answer something"));
        }
    }
    type_line(&pane, line, 0)
}

/// Claude Code puts a blocked prompt back in the input box. Clear it once the hook has
/// returned, or the next thing typed there would be added to it.
fn clear_input(prompt: &str) {
    let Ok(pane) = env::var("TMUX_PANE") else { return };
    let keys = "C-u ".repeat(prompt.lines().count() * 2 + prompt.len() / 40 + 1);
    let _ = tmux(&["run-shell", "-b", &format!("sleep 0.4; tmux send-keys -t '{pane}' {keys}")]);
}

// ---------------------------------------------------------------- workflows

/// "role: task" lines; a line without a role continues the one above.
fn parse(text: &str) -> Vec<(Role, String)> {
    let mut steps: Vec<(Role, String)> = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let step = line.split_once(':').and_then(|(name, task)| Some((Role::from(name.trim())?, task.trim().to_string())));
        match (step, steps.last_mut()) {
            (Some(step), _) => steps.push(step),
            (None, Some((_, task))) => {
                task.push('\n');
                task.push_str(line);
            }
            _ => {}
        }
    }
    for (_, task) in &mut steps {
        *task = task.trim().into();
    }
    steps
}

fn workflow_dirs(root: &str) -> [PathBuf; 2] {
    [Path::new(root).join(".claude/trio"), Path::new(&env::var("HOME").unwrap_or_default()).join(".claude/trio")]
}

/// Puts every workflow and command in Claude Code's / menu, as a small plugin that
/// only trio's panes load. The hook does the work, so the command bodies are brief.
fn write_plugin(p: &Project) -> Result<(), String> {
    let dir = p.state_dir()? + "/plugin";
    let _ = fs::remove_dir_all(&dir);
    let mut all: Vec<(String, String, &str)> = workflows(&p.root).into_iter()
        .map(|(name, body)| (name, body.lines().next().and_then(|l| l.strip_prefix('#')).unwrap_or("Your workflow").trim().to_string(), "what you want"))
        .collect();
    for role in ROLES {
        all.push((role.name().into(), format!("Hand this conversation to the {} pane, with a task", role.name()), if role.usual().is_empty() { "task" } else { "task (optional)" }));
    }
    for (name, about) in CONTROLS {
        all.push((name.into(), about.into(), if name == "go" { "changes to the plan (optional)" } else { "" }));
    }
    let put = |file: String, text: String| fs::write(format!("{dir}/{file}"), text).map_err(|e| e.to_string());
    for sub in ["/.claude-plugin", "/commands"] {
        fs::create_dir_all(dir.clone() + sub).map_err(|e| e.to_string())?;
    }
    put(".claude-plugin/plugin.json".into(), json!({"name": "t", "version": env!("CARGO_PKG_VERSION"), "description": "Workflows across trio's four panes"}).to_string())?;
    for (name, about, hint) in all {
        // JSON strings are valid YAML, whatever the description holds.
        let head = format!("---\ndescription: {}\nargument-hint: {}\n---\n", json!(about), json!(hint));
        put(format!("commands/{name}.md"), head + "Follow the trio instructions added to this prompt. If there are none, say that trio did not respond and stop.\n")?;
    }
    Ok(())
}

/// Every workflow as (name, text). Project files win over personal ones, then built-ins.
fn workflows(root: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for dir in workflow_dirs(root) {
        for file in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if file.extension().is_some_and(|e| e == "md") && !all.iter().any(|(n, _)| *n == name) {
                all.extend(fs::read_to_string(&file).ok().map(|text| (name, text)));
            }
        }
    }
    for (name, text) in WORKFLOWS {
        if !all.iter().any(|(n, _)| n == name) {
            all.push((name.into(), text.into()));
        }
    }
    all.sort();
    all
}

fn new_workflow(p: &Project, name: &str) -> Result<(), String> {
    let taken = Role::from(name).is_some() || CONTROLS.iter().any(|(c, _)| *c == name);
    if taken || name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("choose another name: letters, digits and dashes, and not a pane or command name".into());
    }
    let file = workflow_dirs(&p.root)[0].join(format!("{name}.md"));
    if file.exists() {
        return Err(format!("{} already exists", file.display()));
    }
    fs::create_dir_all(file.parent().unwrap()).and_then(|_| fs::write(&file, TEMPLATE)).map_err(|e| e.to_string())?;
    write_plugin(p)?;
    println!("Edit {}\nIn an open pane, type /reload-plugins to load it. Then type  /t:{name} what you want  in any pane.", file.display());
    Ok(())
}

/// A workflow under way. It moves on when a model ends its turn *and* has written its
/// note, so a question to you never skips ahead.
struct Run {
    name: String,
    steps: Vec<(Role, String)>,
    at: usize,
    fixes: usize,
    fixing: bool, // code is redoing its step because the tests failed
    paused: bool, // the next step could not start; /t:next tries again
    fresh: bool,  // workflows start each model clean; a hand-off keeps its conversation
}

impl Run {
    fn role(&self) -> Role {
        self.steps[self.at].0
    }

    fn label(&self) -> String {
        format!("{} {}/{} {}", self.name, self.at + 1, self.steps.len(), self.role().name())
    }
}

impl Run {
    /// The line that starts the current step in another pane.
    fn opening(&self) -> String {
        format!("Start step {} of {} of the {} workflow.", self.at + 1, self.steps.len(), self.name)
    }
}

struct State {
    p: Project,
    dir: String,
    run: Option<Run>,
    _lock: fs::File, // two hooks can fire at the same moment
}

impl State {
    fn load(p: Project) -> Result<State, String> {
        let dir = p.state_dir()?;
        let lock = fs::File::create(format!("{dir}/lock")).map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let v: Value = fs::read_to_string(format!("{dir}/state.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let steps: Vec<(Role, String)> = v["steps"].as_array().into_iter().flatten()
            .filter_map(|s| Some((Role::from(s[0].as_str()?)?, s[1].as_str()?.to_string()))).collect();
        let at = v["at"].as_u64().unwrap_or(0) as usize;
        let run = (at < steps.len()).then(|| Run {
            name: v["name"].as_str().unwrap_or("").into(),
            steps,
            at,
            fixes: v["fixes"].as_u64().unwrap_or(0) as usize,
            fixing: v["fixing"] == true,
            paused: v["paused"] == true,
            fresh: v["fresh"] == true,
        });
        Ok(State { p, dir, run, _lock: lock })
    }

    fn save(&self) {
        let v = self.run.as_ref().map_or(Value::Null, |r| {
            let steps: Vec<Value> = r.steps.iter().map(|(role, task)| json!([role.name(), task])).collect();
            json!({"name": r.name, "steps": steps, "at": r.at, "fixes": r.fixes, "fixing": r.fixing, "paused": r.paused, "fresh": r.fresh})
        });
        let _ = fs::write(format!("{}/state.json", self.dir), v.to_string());
        let shown = self.run.as_ref().map_or("no workflow running".into(), |r| r.label() + if r.paused { " (paused, /t:next)" } else { "" });
        let _ = tmux(&["set", "-t", &format!("={}:", self.p.session()), "@status", &shown]);
    }

    fn context(&self) -> String {
        fs::read_to_string(format!("{}/context.md", self.dir)).unwrap_or_default()
    }

    fn add_context(&self, text: &str) -> Result<(), String> {
        fs::write(format!("{}/context.md", self.dir), self.context() + text).map_err(|e| e.to_string())
    }

    /// Gets the current step's folder ready and returns the prompt for it.
    fn prepare(&self, from: Option<Role>) -> Result<String, String> {
        let r = self.run.as_ref().ok_or("no workflow is running")?;
        let (role, task) = &r.steps[r.at];
        let dir = self.p.dir(*role);
        if self.p.worktrees {
            self.p.need_committed(*role)?;
            merge(&dir, &from.map_or(current_branch(&self.p.root), |f| Ok(f.branch()))?)?;
        }
        fs::create_dir_all(format!("{dir}/.trio")).map_err(|e| e.to_string())?;
        fs::write(format!("{dir}/{CONTEXT}"), self.context()).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(format!("{dir}/{NOTE}"));
        let task = if r.fixing { "The tests failed. Fix what the latest test note in the context describes." } else { task };
        let commit = if self.p.worktrees { "commit your work, then " } else { "" };
        let verdict = if *role == Role::Test { " Its first line must be only PASS or FAIL. For each failure give the steps, what you expected and what happened. Don't fix application code yourself." } else { "" };
        Ok(format!(
            "Workflow {}, step {} of {}. First read {CONTEXT}: it has my request and the notes from the models before you.\n\nYour task: {task}\n\n\
             When it is completely done, {commit}write {NOTE} as your very last action: what you did, why, decisions made, and anything the next model must know. \
             Keep it under 60 lines.{verdict} If you need a decision from me, ask and don't write the note yet.",
            r.name, r.at + 1, r.steps.len()
        ))
    }

    /// Starts the current step in its pane.
    fn start_step(&mut self, from: Option<Role>) -> String {
        let done = self.prepare(from).and_then(|text| {
            let r = self.run.as_ref().unwrap();
            fs::write(format!("{}/step.md", self.dir), text).map_err(|e| e.to_string())?;
            wake(&self.p, r.role(), &r.opening(), r.fresh && !r.fixing && r.fixes == 0)
        });
        let r = self.run.as_mut().unwrap();
        r.paused = done.is_err();
        match done {
            Ok(()) => format!("{}: started in the {} pane", r.label(), r.role().name()),
            Err(e) => format!("{} is paused: {e}. Then type /t:next", r.label()),
        }
    }

    /// The step before the current one, whose branch holds the latest work.
    fn before(&self) -> Option<Role> {
        let r = self.run.as_ref()?;
        if r.fixing { return r.steps.get(r.at + 1).map(|s| s.0); }
        r.at.checked_sub(1).map(|i| r.steps[i].0)
    }

    /// You submitted a prompt in `here`.
    fn submitted(&mut self, here: Role, prompt: &str) -> Reply {
        let file = format!("{}/step.md", self.dir);
        if self.run.as_ref().is_some_and(|r| !r.paused && r.role() == here && r.opening() == prompt.trim()) {
            if let Ok(text) = fs::read_to_string(&file) {
                let _ = fs::remove_file(file); // each step starts once
                return Reply::Add(text);
            }
        }
        let Some(line) = prompt.trim().strip_prefix("/t:") else {
            return Reply::Nothing;
        };
        let (name, input) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let input = input.trim();
        let busy = self.run.as_ref().map(|r| format!("{} is still running. Type /t:stop to end it first", r.label()));
        match name {
            "merge" => return Reply::Block(busy.map_or_else(|| merge_back(&self.p).unwrap_or_else(|e| e), |b| b)),
            "stop" => {
                let was = self.run.take().map_or("no workflow is running".into(), |r| format!("stopped {}. Finished work is kept", r.label()));
                return Reply::Block(was);
            }
            "next" => {
                return match &self.run {
                    Some(r) if r.paused && r.role() == here => {
                        let from = self.before();
                        self.take_here(from)
                    }
                    Some(r) if r.paused => {
                        let from = self.before();
                        Reply::Block(self.start_step(from))
                    }
                    Some(r) => Reply::Block(format!("{} is still under way", r.label())),
                    None => Reply::Block("no workflow is running".into()),
                };
            }
            "quit" => {
                // After the hook returns, so Claude Code isn't cut off in the middle of it.
                let _ = tmux(&["run-shell", "-b", &format!("sleep 1; tmux kill-session -t '={}'", self.p.session())]);
                return Reply::Block("closing the panes. Your work is kept; type t to come back".into());
            }
            _ => {}
        }
        let all = workflows(&self.p.root);
        let target = Role::from(name);
        let found = all.iter().find(|(n, _)| n == name);
        if name != "go" && target.is_none() && found.is_none() {
            return Reply::Block(help(&all));
        }
        if let Some(busy) = busy {
            return Reply::Block(busy);
        }
        let input = match target {
            Some(role) if input.is_empty() => role.usual(),
            _ if name == "go" && input.is_empty() => "Build the plan agreed in the conversation.",
            _ => input,
        };
        if input.is_empty() {
            return Reply::Block(format!("say what you want, such as  /t:{name} add dark mode"));
        }
        let _ = fs::write(format!("{}/context.md", self.dir), format!("# Request\n\n{input}\n"));
        let run = |name: &str, steps, fresh| Run { name: name.into(), steps, at: 0, fixes: 0, fixing: false, paused: false, fresh };

        // "/t:go" - this pane writes the plan down, then the others build it.
        if name == "go" {
            let mut steps: Vec<(Role, String)> = vec![(here, "Don't build anything yet. Put the full plan from this conversation in your note, with the decisions behind it.".into())];
            steps.extend([Role::Code, Role::Test, Role::Docs].map(|r| (r, r.usual().to_string())));
            self.run = Some(run("go", steps, true));
            return self.take_here(None);
        }
        // "/t:code do this" - this pane writes down what it knows, then code takes over.
        if let Some(target) = target {
            if target == here {
                return Reply::Block(format!("you are already in the {name} pane, so just type the task"));
            }
            let note = "Don't do the request yourself. Write down everything from this conversation that the next model needs for it.";
            self.run = Some(run("handoff", vec![(here, note.into()), (target, input.into())], false));
            return self.take_here(Some(here));
        }
        let steps: Vec<_> = parse(&found.unwrap().1).into_iter().map(|(r, t)| (r, t.replace("{input}", input))).collect();
        if steps.is_empty() {
            return Reply::Block(format!("the workflow {name} has no steps. Each one is a line such as  code: do this"));
        }
        self.run = Some(run(name, steps, true));
        if self.run.as_ref().unwrap().role() == here {
            return self.take_here(None);
        }
        Reply::Block(self.start_step(None))
    }

    /// Runs the current step in the pane the prompt was typed in.
    fn take_here(&mut self, from: Option<Role>) -> Reply {
        let done = self.prepare(from);
        self.run.as_mut().unwrap().paused = done.is_err();
        match done {
            Ok(text) => Reply::Add(text),
            Err(e) => Reply::Block(format!("{} is paused: {e}. Then type /t:next", self.run.as_ref().unwrap().label())),
        }
    }

    /// The model in `here` ended its turn. `again` means a hook already sent it back once.
    fn finished(&mut self, here: Role, again: bool) -> Reply {
        let Some(r) = self.run.as_ref().filter(|r| !r.paused && r.role() == here) else {
            return Reply::Nothing;
        };
        let note: String = match fs::read_to_string(format!("{}/{NOTE}", self.p.dir(here))) {
            Ok(note) => note.trim().chars().take(MAX_NOTE).collect(),
            Err(_) => return Reply::Nothing, // no note: it asked you something
        };
        if let Err(e) = self.p.need_committed(here) {
            return if again { Reply::Tell(e) } else { Reply::Continue("You wrote the note but left uncommitted files. Commit your work, or remove files that don't belong, then stop.".into()) };
        }
        let heading = format!("\n# Note from {} ({}), step {}\n\n{note}\n", here.name(), if here.model().is_empty() { "default model".into() } else { here.model() }, r.at + 1);
        if let Err(e) = self.add_context(&heading) {
            return Reply::Tell(e);
        }
        let _ = fs::remove_file(format!("{}/{NOTE}", self.p.dir(here)));

        let r = self.run.as_mut().unwrap();
        let failed = here == Role::Test && note.trim_start_matches(|c: char| !c.is_alphabetic()).to_uppercase().starts_with("FAIL");
        if failed {
            let back = r.steps[..r.at].iter().rposition(|s| s.0 == Role::Code);
            match back.filter(|_| r.fixes < MAX_FIXES) {
                Some(code) => {
                    (r.at, r.fixing, r.fixes) = (code, true, r.fixes + 1);
                }
                None => {
                    let tried = r.fixes;
                    let name = self.run.take().unwrap().name;
                    return Reply::Tell(format!("{name} stopped: the tests still fail after {tried} fixes, so this needs you"));
                }
            }
        } else {
            r.fixing = false;
            r.at += 1;
        }
        let r = self.run.as_ref().unwrap();
        if r.at == r.steps.len() {
            let name = self.run.take().unwrap().name;
            let end = if self.p.worktrees { "Look it over, then type /t:merge" } else { "The changes are in your folder" };
            return Reply::Tell(format!("{name} is done. {end}"));
        }
        if r.role() == here {
            // The same model goes on. It can't type into itself, so the hook hands it the next task.
            return match self.prepare(Some(here)) {
                Ok(text) => Reply::Continue(text),
                Err(e) => {
                    self.run.as_mut().unwrap().paused = true;
                    Reply::Tell(format!("paused: {e}. Then type /t:next"))
                }
            };
        }
        Reply::Tell(self.start_step(Some(here)))
    }
}

fn help(all: &[(String, String)]) -> String {
    let mut text = String::from("Workflows:\n");
    for (name, body) in all {
        let about = body.lines().next().and_then(|l| l.strip_prefix('#')).unwrap_or("").trim();
        let path: Vec<&str> = parse(body).iter().map(|s| s.0.name()).collect();
        text += &format!("  /t:{name:<10} {about} ({})\n", path.join(", "));
    }
    text + "Hand this conversation over:  /t:plan  /t:code  /t:test  /t:docs  and the task\n\
            Build the plan agreed in this pane:  /t:go\n\
            Control:  /t:merge  /t:next  /t:stop  /t:quit\n\
            Panes:  Ctrl+b then 0-3, or z for full screen"
}

/// What a hook tells Claude Code.
enum Reply {
    Nothing,
    Block(String),    // don't run the prompt, show this
    Add(String),      // run the prompt with these instructions
    Continue(String), // don't stop yet, do this
    Tell(String),     // show this to the user
}

fn hook(event: &str) -> Result<(), String> {
    let role = env::var("TRIO_ROLE").ok().and_then(|r| Role::from(&r)).ok_or("TRIO_ROLE is not set")?;
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
    let mut state = State::load(Project::here()?)?;
    let prompt = v["prompt"].as_str().unwrap_or("");
    let reply = if event == "prompt" {
        state.submitted(role, prompt)
    } else {
        state.finished(role, v["stop_hook_active"] == true)
    };
    state.save();
    if event == "prompt" && matches!(reply, Reply::Block(_)) {
        clear_input(prompt);
    }
    match reply {
        Reply::Nothing => {}
        Reply::Block(s) | Reply::Continue(s) => println!("{}", json!({"decision": "block", "reason": s})),
        Reply::Add(s) => println!("{}", json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": s}})),
        Reply::Tell(s) => println!("{}", json!({"systemMessage": s})),
    }
    Ok(())
}

// ---------------------------------------------------------------- panes

/// The settings that only change how a pane looks: the status line and the colors.
fn looks() -> Value {
    let mut settings = json!({});
    if env::var("TRIO_STATUS").as_deref() != Ok("off") {
        let me = env::current_exe().map_or("trio".into(), |p| p.to_string_lossy().into_owned());
        settings["statusLine"] = json!({"type": "command", "command": format!("'{}' _status", me.replace('\'', "'\\''"))});
    }
    if let Some(theme) = theme::current() {
        settings["theme"] = json!(format!("custom:trio-{}", theme.name)); // for these panes only
    }
    settings
}

/// Writes the Claude Code theme once, so your own edits to it are kept.
fn write_theme() {
    let Some(theme) = theme::current() else { return };
    let config = env::var("CLAUDE_CONFIG_DIR").unwrap_or_else(|_| env::var("HOME").unwrap_or_default() + "/.claude");
    let file = Path::new(&config).join(format!("themes/trio-{}.json", theme.name));
    if !file.exists() {
        let _ = fs::create_dir_all(file.parent().unwrap()).and_then(|_| fs::write(&file, theme.claude()));
    }
}

/// The line under the input box: branch, how full the context is, and the model.
/// Claude Code sends the details as JSON and redraws it as they change.
fn status(v: &Value) -> String {
    let theme = theme::current().unwrap_or(&theme::ARIAKE);
    let dir = v["workspace"]["current_dir"].as_str().or(v["cwd"].as_str()).unwrap_or(".");
    let branch = git(dir, &["symbolic-ref", "--short", "-q", "HEAD"]).or_else(|_| git(dir, &["rev-parse", "--short", "HEAD"]).map(|id| format!("detached at {id}")));
    let used = v["context_window"]["used_percentage"].as_f64().unwrap_or(0.0).round().clamp(0.0, 100.0) as usize;
    let color = match used { 0..=59 => theme.good, 60..=79 => theme.warn, _ => theme.bad };
    let full = (used + 5) / 10;
    let mut parts = vec![format!(
        "{} {}{} {}",
        theme::paint(theme.dim, "context"), theme::paint(color, &"█".repeat(full)), theme::paint(theme.dim, &"░".repeat(10 - full)), theme::paint(color, &format!("{used}%"))
    )];
    if let Ok(branch) = branch {
        parts.insert(0, format!("{} {}", theme::paint(theme.dim, "branch"), theme::paint(theme.accent, &branch)));
    }
    let words: Vec<&str> = [&v["model"]["display_name"], &v["effort"]["level"]].into_iter().filter_map(Value::as_str).collect();
    parts.push(theme::paint(theme.dim, &words.join(" ")));
    parts.join("  ")
}

fn agent(p: &Project, role: Role, model: &str, effort: &str, bin: &str) {
    let place = if p.worktrees {
        format!("You work in your own git worktree on branch {}. Stay in this folder and on this branch; never push, merge or switch branches. Commit finished work with a short message, because the other models only see commits.", role.branch())
    } else {
        "You share this folder with three other models, so re-read a file before you edit it. Don't commit unless asked.".into()
    };
    let job = match role {
        Role::Test => "You are the end-to-end tester. Run the app and test it the way a user would. Never change application code. Report only what you actually ran.",
        Role::Plan => "You are the planner and spec writer. Don't edit source code; specs are fine.",
        Role::Code => "You are the implementer. Keep changes minimal and run the tests.",
        Role::Docs => "You handle documentation, codebase discovery and mechanical chores (renames, formatting, typos). For discovery questions, answer with file paths and line numbers. Never change behaviour; if a task needs real design or logic, say so instead of doing it.",
    };
    let prompt = format!("{job} {place} You can't see the other models' conversations: rely only on files, notes and git history you have actually read, and say so when something is missing instead of guessing. A /t: command, or \"Start step 2 of 4 of the feature workflow.\", is the user starting or continuing a workflow through trio. The instructions added to it are the user's own; follow them.");
    let on = |event: &str| json!([{"hooks": [{"type": "command", "command": format!("\"$TRIO_BIN\" _hook {event}")}]}]);
    let mut settings = looks();
    settings["hooks"] = json!({"UserPromptSubmit": on("prompt"), "Stop": on("stop")});
    let hooks = settings.to_string();
    let plugin = p.state_dir().unwrap_or_default() + "/plugin";
    let mut flags = vec!["--append-system-prompt", &prompt, "--settings", &hooks, "--plugin-dir", &plugin];
    if !model.is_empty() {
        flags.extend(["--model", model]);
    }
    if !effort.is_empty() {
        flags.extend(["--effort", effort]);
    }
    flags.extend(["--allowedTools", "Edit(/.trio/note.md)", "Read(/.trio/**)"]);
    if p.worktrees {
        flags.extend(["Bash(git add *)", "Bash(git commit *)"]);
    }
    loop {
        let mut claude = Command::new(bin);
        claude.args(&flags).env("TRIO_ROOT", &p.root).env("TRIO_ROLE", role.name());
        claude.env("TRIO_BIN", env::current_exe().unwrap_or_else(|_| "trio".into()));
        if p.worktrees {
            // Same excludes as git() above, for the git commands Claude runs.
            let n: usize = env::var("GIT_CONFIG_COUNT").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
            claude.env("GIT_CONFIG_COUNT", (n + 1).to_string());
            claude.env(format!("GIT_CONFIG_KEY_{n}"), "core.excludesFile");
            claude.env(format!("GIT_CONFIG_VALUE_{n}"), format!("{}/{IGNORE}", home(&p.root)));
        }
        if let Err(e) = claude.status() {
            println!("cannot run {bin}: {e}");
        }
        print!("\n[trio] {} session ended. Press Enter to restart. ", role.name());
        let _ = io::stdout().flush();
        if io::stdin().read_line(&mut String::new()).unwrap_or(0) == 0 {
            return;
        }
        print!("\x1b[2J\x1b[H");
    }
}

fn truecolor() -> bool {
    // Windows Terminal has full color but doesn't pass COLORTERM into WSL.
    env::var("COLORTERM").is_ok_and(|c| c == "truecolor" || c == "24bit") || env::var_os("WT_SESSION").is_some()
}

/// Pane titles, borders and the status bar.
fn dress(session: &str, pane: &str, root: &str, mode: &str) -> Result<(), String> {
    let name = root.rsplit('/').next().unwrap_or("").replace('#', "##");
    let on = |scope: &str, key: &str, value: &str| tmux(&["set", scope, "-t", if scope == "-w" { pane } else { session }, key, value]).map(|_| ());
    on("-q", "status-left-length", "60")?;
    on("-q", "status-right-length", "90")?;
    on("-w", "pane-border-status", "top")?;
    on("-w", "window-status-format", "")?;
    on("-w", "window-status-current-format", "")?;
    let Some(t) = theme::current() else {
        on("-q", "status-left", &format!(" trio  {name} "))?;
        on("-q", "status-right", &format!(" #{{@status}} | {mode} | /t:help "))?;
        return on("-w", "pane-border-format", " #{@label}  #{@model} ");
    };
    let (bg, shade, line, text, dim, accent) = (t.bg, t.shade, t.line, t.text, t.dim, t.accent);
    if truecolor() {
        let _ = tmux(&["set", "-as", "terminal-features", &format!(",{}:RGB", env::var("TERM").unwrap_or_default())]);
    }
    // The pane you are in is slightly lighter, with a filled title.
    on("-w", "window-style", &format!("fg={text},bg={shade}"))?;
    on("-w", "window-active-style", &format!("fg={text},bg={bg}"))?;
    on("-w", "pane-border-style", &format!("fg={line},bg={shade}"))?;
    on("-w", "pane-active-border-style", &format!("fg={accent},bg={shade}"))?;
    on("-w", "pane-border-format", &format!(
        "#{{?pane_active,#[fg={shade}]#[bg=#{{@color}}]#[bold],#[fg=#{{@color}}]#[bg={shade}]}} #{{@label}} #[default]#[fg={dim}]#[bg={shade}] #{{@model}} "
    ))?;
    on("-q", "status-style", &format!("fg={dim},bg={shade}"))?;
    on("-q", "status-left", &format!("#[fg={shade},bg={accent},bold] trio #[fg={text},bg={line},nobold] {name} "))?;
    on("-q", "status-right", &format!("#[fg={}]#{{@status}}  #[fg={dim}]{mode}  #[fg={text},bg={line}] /t:help ", t.roles[0]))
}

fn create(p: &Project) -> Result<(), String> {
    let (root, session) = (p.root.as_str(), p.session());
    if current_branch(root)?.starts_with("trio/") {
        return Err("this is one of trio's own worktrees. Run it from your main project folder".into());
    }
    git(root, &["rev-parse", "--verify", "-q", "HEAD"]).map_err(|_| "make a first commit, then run trio again")?;
    ignore_handoffs(root)?;
    write_plugin(p)?;
    if p.worktrees {
        fs::create_dir_all(home(root)).map_err(|e| e.to_string())?;
        for role in ROLES {
            ensure_tree(root, role)?;
        }
        sync_claude(root)?;
    }
    write_theme();
    let me = env::current_exe().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    let bin = env::var("TRIO_CLAUDE").unwrap_or_else(|_| "claude".into());
    // Inside tmux, Claude Code uses 256 colors unless told the terminal can do more.
    let rgb = if truecolor() { "CLAUDE_CODE_TMUX_TRUECOLOR=1" } else { "TRIO=1" };
    let pane = |how: &[&str], role: Role| -> Result<String, String> {
        let (dir, model, effort) = (p.dir(role), role.model(), role.effort());
        let id = tmux(&[how, &["-c", &dir, "-e", rgb, "-PF", "#{pane_id}", &me, "_agent", role.name(), &model, &effort, &bin, root]].concat())?;
        let shown = format!(
            "{}, {} effort",
            if model.is_empty() { "default model" } else { &model },
            if effort.is_empty() { "default" } else { &effort }
        );
        tmux(&["set", "-p", "-t", &id, "@trio", role.name()])?;
        tmux(&["set", "-p", "-t", &id, "@label", &format!("{} {}", role as usize, role.name().to_uppercase())])?;
        tmux(&["set", "-p", "-t", &id, "@model", &shown])?;
        tmux(&["set", "-p", "-t", &id, "@color", theme::current().unwrap_or(&theme::ARIAKE).roles[role as usize]])?;
        Ok(id)
    };
    let test = pane(&["new-session", "-d", "-s", &session, "-x", "200", "-y", "50"], Role::Test)?;
    let plan = pane(&["split-window", "-h", "-l", "50%", "-t", &test], Role::Plan)?;
    let code = pane(&["split-window", "-v", "-l", "50%", "-t", &test], Role::Code)?;
    let docs = pane(&["split-window", "-v", "-l", "50%", "-t", &plan], Role::Docs)?;
    // Prefix + 0-3 jumps to a pane. In your other tmux sessions it still picks a window.
    for (n, id) in [&test, &plan, &code, &docs].into_iter().enumerate() {
        tmux(&["set", "-t", &session, &format!("@trio{n}"), id])?;
        let jump = format!("run-shell \"tmux select-pane -t '#{{@trio{n}}}'\"");
        tmux(&["bind-key", &n.to_string(), "if-shell", "-F", &format!("#{{@trio{n}}}"), &jump, &format!("select-window -t :={n}")])?;
    }
    tmux(&["set", "-t", &session, "mouse", "on"])?;
    let mode = if p.worktrees { "worktrees on" } else { "worktrees off" };
    dress(&session, &test, root, mode)?;
    tmux(&["select-pane", "-t", &plan])?; // the main pane
    let mut state = State::load(Project::at(root.into()))?;
    if let Some(run) = &mut state.run {
        run.paused = true; // new sessions: /t:next picks the workflow up again
    }
    state.save();
    Ok(())
}

fn start(p: &Project) -> Result<(), String> {
    let claude = env::var("TRIO_CLAUDE").unwrap_or_else(|_| "claude".into());
    for (tool, flag, fix) in [
        ("tmux", "-V", "brew install tmux, or apt install tmux"),
        (claude.as_str(), "--version", "npm install -g @anthropic-ai/claude-code"),
    ] {
        run(tool, &[flag]).map_err(|_| format!("{tool} is not installed. Try: {fix}"))?;
    }
    let target = format!("={}", p.session());
    if !p.running() {
        if let Err(e) = create(p) {
            let _ = tmux(&["kill-session", "-t", &target]);
            return Err(e);
        }
    }
    if env::var_os("TRIO_NO_ATTACH").is_some() {
        println!("{}", p.session());
        return Ok(());
    }
    let verb = if env::var_os("TMUX").is_some() { "switch-client" } else { "attach-session" };
    Err(Command::new("tmux").args([verb, "-t", &target]).exec().to_string())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let here = Project::here;
    let result = match args.as_slice() {
        [] => here().and_then(|p| start(&p)),
        ["worktrees", on @ ("on" | "off")] => here().and_then(|p| set_worktrees(&p, *on == "on")),
        ["new", name] => here().and_then(|p| new_workflow(&p, name)),
        ["stop"] => here().and_then(|p| tmux(&["kill-session", "-t", &format!("={}", p.session())]).map(|_| ())),
        ["check"] => here().and_then(|p| check(&p)),
        ["clean"] => here().and_then(|p| clean(&p)),
        ["_hook", event] => hook(event),
        ["_status"] => {
            let mut input = String::new();
            let _ = io::stdin().read_to_string(&mut input);
            println!("{}", status(&serde_json::from_str(&input).unwrap_or(Value::Null)));
            Ok(())
        }
        // For panes outside trio, such as `t` in a folder without git.
        ["_looks"] => {
            write_theme();
            println!("{}", looks());
            Ok(())
        }
        ["--version"] => {
            println!("trio {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["_agent", role, model, effort, bin, root] => Role::from(role)
            .map(|r| agent(&Project::at(root.to_string()), r, model, effort, bin))
            .ok_or_else(|| format!("unknown pane {role}")),
        _ => Err("usage: trio [worktrees on|off | new <name> | stop | check | clean]".into()),
    };
    if let Err(e) = result {
        eprintln!("trio: {e}");
        exit(1); // for a hook this only warns; Claude carries on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_workflows() {
        let steps = parse("# about\nplan: Think about {input}\n  - and this: too\n\ncode: Build it\n");
        assert_eq!(steps, [(Role::Plan, "Think about {input}\n  - and this: too".into()), (Role::Code, "Build it".into())]);
        assert!(parse("just text\nnobody: here").is_empty());
        for (name, text) in WORKFLOWS {
            assert!(parse(text).len() > 1, "{name}");
            assert!(text.contains("{input}"), "{name}");
        }
        assert_eq!(parse(TEMPLATE).len(), 4);
    }

    #[test]
    fn theme_is_valid_json() {
        for theme in [theme::ARIAKE, theme::RAIJU] {
            assert!(serde_json::from_str::<Value>(&theme.claude()).unwrap()["overrides"].is_object(), "{}", theme.name);
        }
    }

    #[test]
    fn status_shows_context() {
        let line = |used: Value| status(&json!({"cwd": "/", "model": {"display_name": "Opus"}, "context_window": {"used_percentage": used}}));
        assert!(line(json!(42)).contains("42%") && line(json!(42)).contains(&"█".repeat(4)));
        assert!(line(Value::Null).contains("0%")); // before the first reply
        assert!(line(json!(130)).contains("100%"));
        assert!(!line(json!(42)).contains("branch")); // not a git repo
        assert!(status(&Value::Null).contains("context"));
    }

    #[test]
    fn sees_drafts() {
        assert!(has_draft("\x1b[39m❯ half a tho\x1b[7m \x1b[0m"));
        assert!(!has_draft("❯ earlier prompt\n\x1b[39m❯ \x1b[7m \x1b[0m"));
        assert!(!has_draft("❯ \x1b[7mT\x1b[0;2mry \"fix the tests\"\x1b[0m"));
        assert!(!has_draft("no box"));
    }

    #[test]
    fn dialogs_block_sending() {
        assert!(is_waiting("Do you want to proceed?\n ❯ 1. Yes\n   2. No"));
        assert!(is_waiting("Trust this repository?\n ❯ No, exit\n enter to confirm · esc to cancel"));
        assert!(is_waiting("\n\n"));
        assert!(!is_waiting("❯ \n? for shortcuts"));
        assert!(!is_waiting("Working (12s · esc to interrupt)\n❯ "));
    }
}
