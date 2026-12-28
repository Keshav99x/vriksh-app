//! The Git of a project: what changed, saving it, and sending it to the place on the web that the user has set.
//!
//! All of it runs the user's own Git, so its settings and its sign-in count here too. Vriksh sees neither. Nothing is ever
//! sent by force, and nothing is thrown away: changes that are not wanted are put aside, where Git keeps them.

use crate::secrets::surely_holds_one;
use crate::snapshots::{lines, look::holds_keys, Line};
use std::collections::{BTreeSet, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

const QUICK: Duration = Duration::from_secs(30);
/// Sending can take long, and so can a sign-in in between.
const LONG: Duration = Duration::from_secs(15 * 60);
/// So many of the last saves are listed.
const MOST_SAVES: usize = 40;
/// So much of what would be sent is looked through for keys, in bytes.
const MOST_READ: u64 = 40_000_000;
/// GitHub takes no larger file.
const LARGEST: u64 = 100 << 20;

/// What stands in the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// There is no Git on this PC.
    NoGit,
    /// The folder has no Git yet.
    NotYet,
    /// Git does not know the name and the address of the user.
    NoName,
    /// Here and on the web there are saves that the other side does not have.
    Apart,
    Other(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoGit => "Git is not on this PC.",
            Self::NotYet => "This project does not use Git yet.",
            Self::NoName => "Git does not know your name yet.",
            Self::Apart => "There are saves on the web that are not here, and saves here that are not there. Both have to be joined first.",
            Self::Other(why) => why,
        })
    }
}

type Result<T> = std::result::Result<T, Trouble>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Changed,
    New,
    Deleted,
    /// Two versions of it have to be joined.
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// In the repository, with forward slashes.
    pub path: String,
    pub kind: Kind,
}

/// One commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Save {
    pub id: String,
    pub title: String,
    pub who: String,
    /// In seconds since 1970.
    pub when: i64,
    /// It is only on this PC.
    pub here: bool,
}

/// Changes that were put aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aside {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub branch: String,
    pub branches: Vec<String>,
    pub files: Vec<File>,
    pub saves: Vec<Save>,
    pub aside: Vec<Aside>,
    /// The name of the place on the web that it is sent to.
    pub remote: Option<String>,
    /// Its page, if it has one.
    pub page: Option<String>,
    /// The branch is there too.
    pub sent: bool,
    /// How many saves are only here, and how many only there. The second is known since Git last asked.
    pub ahead: usize,
    pub behind: usize,
    /// What Git is in the middle of, such as "merge".
    pub amid: Option<&'static str>,
}

impl State {
    /// Whether there is something to send.
    pub fn can_send(&self) -> bool {
        !self.saves.is_empty() && !self.branch.is_empty() && (!self.sent || self.ahead > 0)
    }
}

/// What Git said, and whether it did it.
struct Said {
    out: Vec<u8>,
    err: String,
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_end().to_owned()
}

fn parts(bytes: &[u8]) -> Vec<String> {
    bytes.split(|b| *b == 0).filter(|part| !part.is_empty()).map(|part| String::from_utf8_lossy(part).into_owned()).collect()
}

/// Runs Git in a folder. The files go to its input, because a command line has a longest length.
fn run(folder: &Path, args: &[&str], files: Option<&[String]>, patience: Duration) -> std::result::Result<Said, Said> {
    let mut command = Command::new("git");
    command.args(["-c", "core.quotepath=false", "-c", "core.fsmonitor=false", "--literal-pathspecs", "-C"]).arg(folder).args(args);
    command.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C").env("LANGUAGE", "C");
    if files.is_none() {
        // Only looking must not stand in the way of an agent that uses Git at the same time.
        command.env("GIT_OPTIONAL_LOCKS", "0");
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let failed = |err: String| Said { out: Vec::new(), err };
    let mut child = command
        .stdin(if files.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| failed(if error.kind() == std::io::ErrorKind::NotFound { MISSING.into() } else { error.to_string() }))?;
    if let (Some(mut input), Some(files)) = (child.stdin.take(), files) {
        let names = files.join("\0");
        std::thread::spawn(move || _ = input.write_all(names.as_bytes()));
    }
    let (sender, done) = channel();
    for (which, pipe) in [child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stderr.take().map(|p| Box::new(p) as _)].into_iter().enumerate() {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut all = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.by_ref().take(MOST_READ).read_to_end(&mut all);
                // The rest is let through, so that Git can end.
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            }
            let _ = sender.send((which, all));
        });
    }
    let end = std::time::Instant::now() + patience;
    let mut said = [Vec::new(), Vec::new()];
    for _ in 0..2 {
        match done.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) {
            Ok((which, all)) => said[which] = all,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("Git took too long and was stopped.".into()));
            }
        }
    }
    let [out, err] = said;
    let said = Said { out, err: text(&err) };
    if child.wait().is_ok_and(|status| status.success()) { Ok(said) } else { Err(said) }
}

const MISSING: &str = "\0missing";

/// What went wrong, in words that help.
fn why(said: &Said) -> Trouble {
    let all = format!("{}\n{}", said.err, text(&said.out));
    let low = all.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| low.contains(word));
    let other = |words: &str| Trouble::Other(words.to_owned());
    match () {
        () if said.err == MISSING => Trouble::NoGit,
        () if has(&["not a git repository"]) => Trouble::NotYet,
        () if has(&["tell me who you are", "unable to auto-detect email", "empty ident name"]) => Trouble::NoName,
        () if has(&["gh013", "push protection"]) => other("GitHub found a key or a password in what you send and refused it. Take it out of the project, also out of the older saves, then send again."),
        () if has(&["gh007"]) => other("GitHub refused it, because it would show an email address that you keep private. Use GitHub's no-reply address in Git, or allow it in GitHub's email settings."),
        () if has(&["gh001", "exceeds github's file size limit"]) => other("GitHub takes no file above 100 MB. Take the large file out of the saves that were not sent yet, then send again."),
        () if has(&["gh006", "protected branch"]) => other("This branch is protected there. Make a new branch, send that, and open a pull request."),
        () if has(&["non-fast-forward", "fetch first", "not possible to fast-forward", "diverging branches", "have diverged"]) => Trouble::Apart,
        () if has(&["would be overwritten"]) => other("Files that you changed here were changed there too. Save them or put them aside first."),
        () if has(&["authentication failed", "could not read username", "could not read password", "invalid username", "terminal prompts disabled"]) => other("The sign-in was not accepted. Try again, and sign in when Git asks in its own window."),
        () if has(&["permission to", "403", "permission denied"]) => other("This account may not send to that repository."),
        () if has(&["repository not found", "does not appear to be a git repository", "' not found"]) => other("There is no such repository, or your account cannot see it."),
        () if has(&["could not resolve host", "failed to connect", "unable to access", "timed out"]) => other("The place on the web could not be reached. Check your internet and try again."),
        () if has(&["index.lock"]) => other("Another program is using Git in this project at the moment. Try again when it is done."),
        () if has(&["conflict", "needs merge", "unmerged"]) => other("Two versions of the same lines have to be joined first. Your agent can do that."),
        () => {
            let line = said.err.lines().map(str::trim).find(|line| line.starts_with("fatal:") || line.starts_with("error:")).or(said.err.lines().last()).unwrap_or_default();
            let line = line.trim_start_matches("fatal:").trim_start_matches("error:").trim();
            Trouble::Other(if line.is_empty() { "Git could not do this.".into() } else { format!("Git said: {line}") })
        }
    }
}

/// The page of a repository on the web, however its address is written. Nothing of a sign-in in it is kept.
pub fn page_of(address: &str) -> Option<String> {
    let address = address.trim();
    let rest = match address.split_once("://") {
        Some(("https" | "http" | "ssh", rest)) => rest.to_owned(),
        Some(_) => return None,
        None => address.split_once(':').filter(|(host, _)| host.contains('@')).map(|(host, path)| format!("{host}/{path}"))?,
    };
    let (host, path) = rest.split_once('/')?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    let path = path.trim_matches('/').trim_end_matches(".git");
    let fine = |c: char| c.is_ascii_alphanumeric() || "-._~/".contains(c);
    (host.contains('.') && host.chars().all(fine) && path.contains('/') && path.chars().all(fine)).then(|| format!("https://{host}/{path}"))
}

/// The Git of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// Where the repository begins. The project can be a folder inside of it.
    root: PathBuf,
    /// The project in the repository, with a slash at its end, or nothing.
    inside: String,
}

impl Repo {
    pub fn of(project: &Path) -> Result<Self> {
        let said = run(project, &["rev-parse", "--show-toplevel", "--show-prefix"], None, QUICK).map_err(|said| why(&said))?;
        let said = String::from_utf8_lossy(&said.out).into_owned();
        let mut lines = said.lines();
        let root = lines.next().filter(|root| !root.is_empty()).ok_or(Trouble::NotYet)?;
        Ok(Self { root: root.into(), inside: lines.next().unwrap_or_default().to_owned() })
    }

    /// Begins to use Git in a project.
    pub fn start(project: &Path) -> Result<Self> {
        run(project, &["init", "-q", "-b", "main"], None, QUICK).map_err(|said| why(&said))?;
        Self::of(project)
    }

    /// Only looks.
    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        run(&self.root, args, None, QUICK).map(|said| said.out).map_err(|said| why(&said))
    }

    fn line(&self, args: &[&str]) -> Option<String> {
        self.git(args).ok().map(|out| text(&out)).filter(|line| !line.is_empty())
    }

    /// Changes something.
    fn does(&self, args: &[&str], files: &[String], patience: Duration) -> Result<String> {
        run(&self.root, args, Some(files), patience).map(|said| text(&said.out)).map_err(|said| why(&said))
    }

    /// The place that is sent to: the one that the branch has, or `origin`, or the first.
    fn remote(&self, branch: &str) -> Option<String> {
        let all = self.line(&["remote"])?;
        let set = self.line(&["config", "--get", &format!("branch.{branch}.remote")]).filter(|name| all.lines().any(|one| one == name));
        set.or_else(|| all.lines().find(|name| *name == "origin").or(all.lines().next()).map(str::to_owned))
    }

    pub fn state(&self) -> Result<State> {
        let mut state = State::default();
        let place = if self.inside.is_empty() { "." } else { &self.inside };
        let out = self.git(&["status", "--porcelain=v2", "--branch", "--no-renames", "--untracked-files=all", "-z", "--", place])?;
        let mut begun = true;
        for part in parts(&out) {
            let mut words = part.splitn(2, ' ');
            let (sign, rest) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
            // The path is the last of so many words, and can have spaces of its own.
            let path = |before: usize| rest.splitn(before + 1, ' ').nth(before).unwrap_or_default().to_owned();
            match sign {
                "#" => match rest.split_once(' ') {
                    Some(("branch.oid", "(initial)")) => begun = false,
                    Some(("branch.head", name)) if name != "(detached)" => state.branch = name.to_owned(),
                    Some(("branch.ab", both)) => {
                        let mut numbers = both.split(' ').map(|n| n.trim_start_matches(['+', '-']).parse().unwrap_or(0));
                        (state.ahead, state.behind) = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
                        state.sent = true;
                    }
                    _ => {}
                },
                "1" => {
                    let kind = match rest.get(..2).unwrap_or_default() {
                        both if both.contains('D') && !self.root.join(path(7)).exists() => Kind::Deleted,
                        both if both.starts_with('A') => Kind::New,
                        _ => Kind::Changed,
                    };
                    state.files.push(File { path: path(7), kind });
                }
                "u" => state.files.push(File { path: path(9), kind: Kind::Conflict }),
                // A folder with a repository of its own ends with a slash. It does not belong to this one.
                "?" if !rest.ends_with('/') => state.files.push(File { path: rest.to_owned(), kind: Kind::New }),
                _ => {}
            }
        }
        state.files.sort_by(|a, b| a.path.to_lowercase().cmp(&b.path.to_lowercase()));
        state.remote = self.remote(&state.branch);
        state.page = state.remote.as_ref().and_then(|name| self.line(&["remote", "get-url", name])).and_then(|address| page_of(&address));
        state.branches = self.line(&["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)", "refs/heads"]).map(|all| all.lines().map(str::to_owned).collect()).unwrap_or_default();
        state.aside = self.line(&["stash", "list", "--format=%H%x1f%gs"]).map(|all| all.lines().filter_map(|line| line.split_once('\x1f')).map(|(id, title)| Aside { id: id.into(), title: title.split_once(": ").map_or(title, |(_, title)| title).into() }).collect()).unwrap_or_default();
        state.amid = self.amid();
        if begun {
            // What no place on the web has yet.
            let here: HashSet<String> = self.line(&["rev-list", "--max-count=2000", "HEAD", "--not", "--remotes"]).map(|all| all.lines().map(str::to_owned).collect()).unwrap_or_default();
            let most = format!("--max-count={MOST_SAVES}");
            let all = String::from_utf8_lossy(&self.git(&["log", &most, "-z", "--format=%H%x1f%s%x1f%an%x1f%ct", "HEAD", "--", place])?).into_owned();
            state.saves = all
                .split('\0')
                .filter_map(|one| {
                    let mut parts = one.trim_start().split('\x1f');
                    let (id, title, who, when) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
                    Some(Save { id: id.into(), title: title.into(), who: who.into(), when: when.trim().parse().unwrap_or(0), here: here.contains(id) })
                })
                .collect();
            if !state.sent {
                state.ahead = here.len();
            }
        }
        Ok(state)
    }

    /// What Git was told to do and has not ended.
    fn amid(&self) -> Option<&'static str> {
        let folder = PathBuf::from(self.line(&["rev-parse", "--absolute-git-dir"])?);
        [("MERGE_HEAD", "merge"), ("rebase-merge", "rebase"), ("rebase-apply", "rebase"), ("CHERRY_PICK_HEAD", "cherry-pick"), ("REVERT_HEAD", "revert")].into_iter().find(|(name, _)| folder.join(name).exists()).map(|(_, what)| what)
    }

    /// A file as it was in a save. Nothing if it was not there.
    fn at(&self, save: &str, path: &str) -> Vec<u8> {
        self.git(&["show", "--no-textconv", &format!("{save}:{path}")]).unwrap_or_default()
    }

    /// The lines of a file that changed since the last save.
    pub fn lines(&self, path: &str) -> std::result::Result<(Vec<Line>, usize), String> {
        let now = self.root.join(path);
        if std::fs::metadata(&now).is_ok_and(|about| about.len() > 1 << 20) {
            return Err("This file is too large to show its lines.".into());
        }
        between(self.at("HEAD", path), std::fs::read(now).unwrap_or_default())
    }

    /// The files of a save.
    pub fn files_of(&self, save: &str) -> Result<Vec<File>> {
        let out = parts(&self.git(&["show", "--format=", "--name-status", "--no-renames", "--first-parent", "-m", "-z", save])?);
        Ok(out.as_chunks::<2>().0.iter().map(|[sign, path]| File { path: path.clone(), kind: match sign.trim() { "A" => Kind::New, "D" => Kind::Deleted, _ => Kind::Changed } }).collect())
    }

    /// The lines of a file that a save changed.
    pub fn lines_of(&self, save: &str, path: &str) -> std::result::Result<(Vec<Line>, usize), String> {
        between(self.at(&format!("{save}^"), path), self.at(save, path))
    }

    /// Which of these files look like they hold keys.
    pub fn worries(&self, files: &[String]) -> Vec<String> {
        let holds = |path: &str| {
            let place = self.root.join(path);
            place.is_file() && (private(path) || std::fs::metadata(&place).is_ok_and(|about| about.len() < 4 << 20) && std::fs::read(&place).is_ok_and(|bytes| surely_holds_one(&String::from_utf8_lossy(&bytes))))
        };
        files.iter().filter(|path| holds(path)).cloned().collect()
    }

    /// The same for all that would be sent. What a later save took out again is still sent along.
    pub fn worries_to_send(&self) -> Result<Vec<String>> {
        let out = self.git(&["log", "-p", "--no-ext-diff", "--no-textconv", "--no-renames", "--no-color", "--src-prefix=a/", "--dst-prefix=b/", "--format=", "--unified=0", "-m", "--first-parent", "HEAD", "--not", "--remotes"])?;
        let (mut found, mut path, mut added) = (BTreeSet::new(), String::new(), String::new());
        let mut settle = |path: &str, added: &mut String| {
            if !path.is_empty() && !added.is_empty() && (private(path) || surely_holds_one(added)) {
                found.insert(path.to_owned());
            }
            added.clear();
        };
        // The head of a file ends with its first "@@". A line that was added can also begin with two more pluses.
        let mut head = true;
        for line in String::from_utf8_lossy(&out).lines() {
            if line.starts_with("diff --git ") {
                settle(&path, &mut added);
                (head, path) = (true, String::new());
            } else if head && line.starts_with("+++ b/") {
                path = line[6..].trim_end_matches('\t').to_owned();
            } else if line.starts_with("@@") {
                head = false;
            } else if !head && line.starts_with('+') {
                added.push_str(&line[1..]);
                added.push('\n');
            }
        }
        settle(&path, &mut added);
        Ok(found.into_iter().collect())
    }

    /// Keeps the chosen files as they are now. What else was prepared for the next save stays prepared.
    pub fn save(&self, files: &[String], words: &str) -> Result<()> {
        if files.is_empty() {
            return Err(Trouble::Other("Choose at least one file.".into()));
        }
        if let Some(large) = files.iter().find(|path| std::fs::metadata(self.root.join(path)).is_ok_and(|about| about.len() > LARGEST)) {
            return Err(Trouble::Other(format!("{large} is larger than 100 MB, and GitHub takes no such file. Leave it out, or let your agent add it to .gitignore.")));
        }
        let amid = self.amid();
        if matches!(amid, Some("rebase")) {
            return Err(Trouble::Other("Git is in the middle of a rebase. Your agent can end it, or you can in the terminal.".into()));
        }
        if amid.is_some() {
            let open = |path: &&String| std::fs::read_to_string(self.root.join(path)).is_ok_and(|text| text.lines().any(|line| line.starts_with("<<<<<<< ")));
            if let Some(path) = files.iter().find(open) {
                return Err(Trouble::Other(format!("{path} still holds two versions of the same lines. Join them first. Your agent can do that.")));
            }
        }
        self.does(&["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"], files, LONG)?;
        let mut args = vec!["commit", "-q", "-m", words];
        // Git ends a merge only as a whole.
        if amid.is_none() {
            args.extend(["--only", "--pathspec-from-file=-", "--pathspec-file-nul"]);
        }
        self.does(&args, files, LONG).map(|_| ())
    }

    /// Takes the newest save back. The files stay as they are. Only for one that was not sent.
    pub fn take_back(&self, save: &str) -> Result<()> {
        if self.line(&["rev-parse", "HEAD"]).as_deref() != Some(save) || self.line(&["branch", "-r", "--contains", save]).is_some() {
            return Err(Trouble::Other("Only the newest save can be taken back, and only before it was sent.".into()));
        }
        if self.line(&["rev-parse", "-q", "--verify", "HEAD^"]).is_none() {
            return self.does(&["update-ref", "-d", "HEAD"], &[], QUICK).map(|_| ());
        }
        self.does(&["reset", "-q", "--soft", "HEAD^"], &[], QUICK).map(|_| ())
    }

    /// Who the saves are from, in this project only.
    pub fn set_name(&self, name: &str, address: &str) -> Result<()> {
        self.does(&["config", "user.name", name.trim()], &[], QUICK)?;
        self.does(&["config", "user.email", address.trim()], &[], QUICK).map(|_| ())
    }

    /// Puts the changes of these files aside. Git keeps them until they are brought back.
    pub fn put_aside(&self, files: &[String], words: &str) -> Result<()> {
        self.does(&["stash", "push", "-q", "-u", "-m", words, "--pathspec-from-file=-", "--pathspec-file-nul"], files, LONG).map(|_| ())
    }

    pub fn bring_back(&self, aside: &str) -> Result<()> {
        // Their places move, so it is looked up now.
        let all = self.line(&["stash", "list", "--format=%H %gd"]).unwrap_or_default();
        let place = all.lines().find_map(|line| line.strip_prefix(aside)).ok_or(Trouble::Other("These changes are no longer there.".into()))?;
        match self.does(&["stash", "pop", "-q", place.trim()], &[], LONG) {
            Err(Trouble::Other(why)) if why.contains("Two versions") => Err(Trouble::Other("The same lines were changed since, so both versions stand in the files now. Join them, or let your agent do it. What was put aside is kept as well.".into())),
            Err(Trouble::Other(why)) if why.contains("already exists") || why.contains("could not restore untracked") => Err(Trouble::Other("A file of the same name is there again. Save it or put it aside first.".into())),
            done => done.map(|_| ()),
        }
    }

    pub fn go_to(&self, branch: &str, new: bool) -> Result<()> {
        // A name that begins with a dash would be read as something else.
        if self.line(&["check-ref-format", "--branch", branch]).as_deref() != Some(branch) {
            return Err(Trouble::Other("A branch cannot have this name. Use letters, digits and dashes.".into()));
        }
        let args: &[&str] = if new { &["switch", "-q", "-c", branch] } else { &["switch", "-q", "--no-guess", branch] };
        self.does(args, &[], LONG).map(|_| ())
    }

    /// Says where the project goes on the web.
    pub fn connect(&self, address: &str) -> Result<()> {
        let address = address.trim();
        if page_of(address).is_none() {
            return Err(Trouble::Other("This is no address of a repository. It looks like https://github.com/name/project.".into()));
        }
        self.does(&["remote", "add", "origin", address], &[], QUICK).map(|_| ())
    }

    /// Sends the branch, never by force.
    pub fn send(&self) -> Result<()> {
        let branch = self.line(&["symbolic-ref", "--short", "-q", "HEAD"]).ok_or_else(|| Trouble::Other("Go to a branch first.".into()))?;
        let remote = self.remote(&branch).ok_or_else(|| Trouble::Other("This project has no place on the web yet.".into()))?;
        let there = self.line(&["config", "--get", &format!("branch.{branch}.merge")]).unwrap_or_else(|| format!("refs/heads/{branch}"));
        self.does(&["push", "-q", "-u", &remote, &format!("refs/heads/{branch}:{there}")], &[], LONG).map(|_| ())
    }

    /// Gets what is new on the web, if nothing has to be joined for that. Returns how many saves came.
    pub fn get(&self) -> Result<usize> {
        let branch = self.line(&["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
        let remote = self.remote(&branch).ok_or_else(|| Trouble::Other("This project has no place on the web yet.".into()))?;
        self.does(&["fetch", "-q", &remote], &[], LONG)?;
        let Some(there) = self.line(&["rev-parse", "--abbrev-ref", "-q", "--verify", "@{upstream}"]) else { return Ok(0) };
        let count = |range: String| self.line(&["rev-list", "--count", &range]).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        let (new, own) = (count(format!("HEAD..{there}")), count(format!("{there}..HEAD")));
        match (new, own) {
            (0, _) => Ok(0),
            (_, 0) => self.does(&["merge", "-q", "--ff-only", &there], &[], LONG).map(|_| new),
            _ => Err(Trouble::Apart),
        }
    }
}

/// Files for keys, but not the examples that come with a project.
fn private(path: &str) -> bool {
    let low = path.to_lowercase();
    holds_keys(path) && ![".example", ".sample", ".template", ".dist", ".pub"].iter().any(|end| low.ends_with(end))
}

/// Git can keep a text with other ends of its lines than the file has. That is no change.
fn between(before: Vec<u8>, after: Vec<u8>) -> std::result::Result<(Vec<Line>, usize), String> {
    let same = |bytes: Vec<u8>| -> Vec<u8> {
        if bytes.contains(&0) {
            return bytes;
        }
        let mut all = Vec::with_capacity(bytes.len());
        for (at, byte) in bytes.iter().enumerate() {
            if *byte != b'\r' || bytes.get(at + 1) != Some(&b'\n') {
                all.push(*byte);
            }
        }
        all
    };
    let (lines, more) = lines::lines(&same(before), &same(after)).ok_or("This is not a text, or a very long one, so its lines cannot be shown.")?;
    if lines.is_empty() { Err("No line is different.".into()) } else { Ok((lines, more)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_of_a_repository_is_known_from_each_kind_of_address() {
        for address in ["https://github.com/a/b.git", "https://user:word@github.com/a/b", "git@github.com:a/b.git", "ssh://git@github.com:22/a/b/"] {
            assert_eq!(page_of(address).as_deref(), Some("https://github.com/a/b"), "{address}");
        }
        for address in ["C:\\work\\b", "/home/b.git", "file:///x/b", "ext::sh -c x", "--upload-pack=x", "https://github.com/", "https://github.com/a b/c"] {
            assert_eq!(page_of(address), None, "{address}");
        }
    }
}
