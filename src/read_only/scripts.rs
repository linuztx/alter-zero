//! Which files a `bash` command runs as scripts (`docs/tools/permissions.md`
//! *What a command runs*): what auto mode's reviewer is shown beside the
//! command, whose own text doesn't say what they do.
//!
//! It follows the forms an agent writes — a script by its path, or handed to a
//! shell or an interpreter, behind `cd`, `sudo`, `timeout` and their like —
//! and names nothing where it can't: a script that isn't shown is reviewed by
//! the command's text, as before, while the wrong file shown in its place
//! would vouch for one nobody looked at. An env file is never named, nor what
//! a script is given to read: what is shown leaves the machine.

use super::lex;

/// How many levels of `bash -c '…'` are followed.
const MAX_DEPTH: usize = 3;

/// How many of an interpreter's words are tried as its script: the values of
/// its own flags may come before it (`python3 -W ignore x.py`).
const MAX_CANDIDATES: usize = 4;

/// How many directories a command may turn out to run in.
const MAX_DIRS: usize = 4;

/// The shells, whose code may be in the command itself (`bash -c '…'`).
const SHELLS: &[&str] = &["sh", "bash", "dash", "zsh", "ksh", "fish", "ash"];

/// The other interpreters, each with the letters of the flags that give it
/// its code, or a module's name, where a script would be. A version at the end
/// of a name (`python3.12`) is not part of it.
const INTERPRETERS: &[(&str, &[char])] = &[
    ("python", &['c', 'm']),
    ("pypy", &['c', 'm']),
    ("node", &['e', 'p']),
    ("nodejs", &['e', 'p']),
    ("deno", &['e']),
    ("bun", &['e', 'p']),
    ("tsx", &['e', 'p']),
    ("ts-node", &['e', 'p']),
    ("ruby", &['e']),
    ("perl", &['e', 'E']),
    ("php", &['r']),
    ("lua", &['e']),
    ("Rscript", &['e']),
    ("osascript", &['e']),
    // Its `-Command` takes code too, but its flags are words, and any may be
    // cut short: code is no file's name, so it names nothing.
    ("pwsh", &[]),
    ("powershell", &[]),
];

/// The programs that run a command somewhere else, handing it the input they
/// are given here.
const ELSEWHERE: &[&str] = &["ssh", "docker", "podman", "kubectl"];

/// The interpreters' flags for a file of variables, which are given one as the
/// next word.
const ENV_FILE_FLAGS: &[&str] = &["--env-file", "--env-file-if-exists"];

/// What may stand before a command in a list or a loop.
const KEYWORDS: &[&str] = &[
    "if", "then", "elif", "else", "while", "until", "do", "!", "{",
];

/// The endings of scripts, by which one is told from the other files a command
/// names.
const ENDINGS: &[&str] = &[
    "sh", "bash", "zsh", "ksh", "fish", "py", "js", "cjs", "mjs", "jsx", "ts", "cts", "mts", "tsx",
    "rb", "pl", "php", "lua", "r", "go", "ps1",
];

/// What a file a command names is, as far as running it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A script, by its ending ([`is_script_name`]) or its `#!` line.
    Script,
    /// Any other, which an interpreter may be handed all the same.
    Other,
}

/// Whether `path` ends the way a script's does.
#[must_use]
pub fn is_script_name(path: &str) -> bool {
    base_name(path).rsplit_once('.').is_some_and(|(_, ending)| {
        ENDINGS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
    })
}

/// Whether `path` is named like a file of variables, which are often
/// credentials.
#[must_use]
pub(crate) fn is_env_name(path: &str) -> bool {
    let name = base_name(path);
    name.starts_with(".env") || name.ends_with(".env")
}

/// A program that starts the one named after it.
struct Starter {
    /// Its name, and the subcommand that starts things.
    words: &'static [&'static str],
    /// Its own flags that take the next word as their value.
    valued: &'static [&'static str],
    /// How many words of its own come before the program.
    operands: usize,
    /// Whether what it starts may be a script by its bare name.
    file: bool,
}

const fn starter(words: &'static [&'static str], valued: &'static [&'static str]) -> Starter {
    Starter {
        words,
        valued,
        operands: 0,
        file: false,
    }
}

const STARTERS: &[Starter] = &[
    starter(
        &["sudo"],
        &[
            "-u", "-g", "-h", "-p", "-C", "-r", "-t", "-T", "-U", "-D", "-R",
        ],
    ),
    starter(&["doas"], &["-u", "-C"]),
    starter(&["env"], &["-u", "-C"]),
    Starter {
        operands: 1,
        ..starter(&["timeout"], &["-s", "-k"])
    },
    starter(&["nohup"], &[]),
    starter(&["setsid"], &[]),
    starter(&["nice"], &["-n"]),
    starter(&["ionice"], &["-c", "-n"]),
    starter(&["stdbuf"], &["-i", "-o", "-e"]),
    starter(&["time"], &["-f", "-o"]),
    starter(&["exec"], &["-a"]),
    starter(&["command"], &[]),
    starter(&["xvfb-run"], &["-n", "-s", "-e", "-f", "-w"]),
    Starter {
        file: true,
        ..starter(
            &["uv", "run"],
            &[
                "--with",
                "--from",
                "--extra",
                "--group",
                "--project",
                "--directory",
                "--env-file",
                "--python",
                "-p",
            ],
        )
    },
    starter(&["poetry", "run"], &[]),
    starter(&["pipenv", "run"], &[]),
    starter(&["pdm", "run"], &[]),
    starter(&["bundle", "exec"], &[]),
    starter(&["pnpm", "exec"], &[]),
    starter(&["npx"], &["-p", "--package"]),
    starter(&["bunx"], &[]),
    Starter {
        file: true,
        ..starter(&["go", "run"], &[])
    },
];

impl Starter {
    /// What `words` name after this one and its own flags, when they open on
    /// it.
    fn started<'w>(&self, words: &'w [String]) -> Option<&'w [String]> {
        let (first, subcommands) = self.words.split_first()?;
        let (program, mut rest) = words.split_first()?;
        if base_name(program) != *first {
            return None;
        }
        for subcommand in subcommands {
            rest = rest.strip_prefix(&[(*subcommand).to_string()])?;
        }
        while let Some((flag, after)) = rest.split_first() {
            if !flag.starts_with('-') {
                break;
            }
            rest = after;
            if flag == "--" {
                break;
            }
            if self.valued.contains(&flag.as_str()) {
                rest = rest.get(1..).unwrap_or_default();
            }
        }
        Some(rest.get(self.operands..).unwrap_or_default())
    }
}

/// The last component of a program's path.
fn base_name(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

/// A program's name: that, less a version at its end (`python3.12`).
fn program_name(program: &str) -> &str {
    base_name(program).trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')
}

fn runs_scripts(name: &str) -> bool {
    SHELLS.contains(&name) || INTERPRETERS.iter().any(|(known, _)| *known == name)
}

/// `NAME=value`, in front of a command or after `env`.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

/// Whether the shell makes something else of `word` than what it says.
fn is_expanded(word: &str) -> bool {
    word.contains(['$', '`', '*', '?', '[', '{'])
}

/// Whether `flag` gives an interpreter its code: `-c`, `-cprint(1)`, the last
/// of a bundle (`-ne`), or the long form.
fn gives_code(flag: &str, letters: &[char]) -> bool {
    if let Some(long) = flag.strip_prefix("--") {
        return matches!(long.split('=').next(), Some("eval" | "print"));
    }
    let Some(short) = flag.strip_prefix('-') else {
        return false;
    };
    let bundle = short.bytes().all(|byte| byte.is_ascii_alphabetic());
    short.starts_with(letters) || (bundle && short.ends_with(letters))
}

/// Whether a shell's `flag` takes the next word as its value: `-o pipefail`,
/// at the end of a bundle too (`-euo pipefail`).
fn takes_value(flag: &str) -> bool {
    match flag.strip_prefix("--") {
        Some(long) => matches!(long, "rcfile" | "init-file"),
        None => flag.starts_with(['-', '+']) && flag.contains(['o', 'O']),
    }
}

/// `path` as seen from where `dir` is.
fn join(dir: &str, path: &str) -> String {
    if dir.is_empty() || path.starts_with(['/', '~']) {
        return path.to_string();
    }
    let dir = dir.trim_end_matches('/');
    format!("{dir}/{}", path.strip_prefix("./").unwrap_or(path))
}

/// The files `command` runs as scripts, each once, in the order it runs them,
/// as paths from the directory it starts in (or from `~`). `look` says what
/// file there is at one, which settles what the words can't: whether a word
/// after an interpreter is its script, the value of a flag, or what the script
/// is to read.
#[must_use]
pub fn scripts_run(command: &str, look: impl Fn(&str) -> Option<FileKind>) -> Vec<String> {
    let mut walk = Walk {
        look: &look,
        found: Vec::new(),
    };
    walk.command(command, vec![String::new()], 0);
    walk.found
}

struct Walk<'a> {
    look: &'a dyn Fn(&str) -> Option<FileKind>,
    found: Vec<String>,
}

impl Walk<'_> {
    /// Follow `command`, started from one of the directories `from`: none when
    /// the words don't say which.
    fn command(&mut self, command: &str, mut from: Vec<String>, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        let Some(parsed) = lex::parse(command) else {
            return;
        };
        for segment in &parsed.segments {
            let (words, file) = started(&segment.words);
            let Some((program, args)) = words.split_first() else {
                continue;
            };
            let input = segment.input.as_deref();
            match program.as_str() {
                "cd" | "pushd" => {
                    let to = moved(&from, args);
                    // A subshell's ends with it, and the words don't say where
                    // that is.
                    if !parsed.hazards.subshell {
                        from.clear();
                    }
                    from.extend(to);
                    from.dedup();
                    from.truncate(MAX_DIRS);
                }
                "popd" => from.clear(),
                // Any other file is as likely to be sourced for the
                // credentials in it, whatever its name.
                "source" | "." => {
                    if let Some(sourced) = args.first() {
                        self.name_scripts(sourced, &from);
                    }
                }
                _ => self.program(program, args, input, file, &from, depth),
            }
        }
    }

    /// Follow one program: a script itself, or what runs one.
    fn program(
        &mut self,
        program: &str,
        args: &[String],
        input: Option<&str>,
        file: bool,
        from: &[String],
        depth: usize,
    ) {
        let name = program_name(program);
        if SHELLS.contains(&name) {
            self.shell(args, input, from, depth);
        } else if let Some((_, code)) = INTERPRETERS.iter().find(|(known, _)| *known == name) {
            // `deno run x.ts`, `bun run x.ts`.
            let args = match args {
                [run, rest @ ..] if run == "run" && matches!(name, "deno" | "bun") => rest,
                args => args,
            };
            let mut flags = args.iter().take_while(|word| word.starts_with('-'));
            if !flags.any(|flag| gives_code(flag, code)) {
                // deno's flag takes a file behind `=` alone: the word after it
                // is the script.
                self.interpreter(args, input, from, name != "deno");
            }
        } else if ELSEWHERE.contains(&name) {
            // `ssh web1 'bash -s' < x.sh`. A path in that command is one over
            // there, and what is no script is what its own reads.
            let mut words = args.iter().flat_map(|word| word.split_whitespace());
            if words.any(|word| runs_scripts(program_name(word)))
                && let Some(input) = input
            {
                self.name_scripts(input, from);
            }
        } else if file || program.contains('/') {
            let files = self.files(program, from);
            self.name(files);
        }
    }

    /// Follow a shell: into its `-c '…'`, or to its script.
    fn shell(&mut self, args: &[String], input: Option<&str>, from: &[String], depth: usize) {
        let mut letters = String::new();
        let mut words = args.iter().map(String::as_str);
        let mut given = words.next();
        while let Some(flag) = given.filter(|word| word.starts_with(['-', '+'])) {
            if !flag.starts_with("--") {
                letters.push_str(flag);
            }
            if takes_value(flag) {
                words.next();
            }
            given = words.next();
        }
        if letters.contains('c') {
            if let Some(command) = given {
                self.command(command, from.to_vec(), depth + 1);
            }
            return;
        }
        // `-s` reads the script from the input, and any words are for it.
        let given = given.filter(|_| !letters.contains('s'));
        if let Some(script) = given.or(input) {
            let files = self.files(script, from);
            self.name(files);
        }
    }

    /// Name what another interpreter is given to run: the first of its words,
    /// or the file it reads its code from when it is given none.
    ///
    /// A word after a flag may be that flag's value (`node -r ./setup.js
    /// app.js`), so the search goes on past one. What it then finds is named
    /// beside the first, so that neither hides the other — when it is a script
    /// too: past its script, a command names what that is to read. A script
    /// that isn't there is still the script, and the words after it are its
    /// own: the first file among them would be somebody's data.
    ///
    /// The file an `--env-file` is given is never one, whatever it is called:
    /// it holds credentials. `env_files` says that flag takes the next word.
    fn interpreter(
        &mut self,
        args: &[String],
        input: Option<&str>,
        from: &[String],
        env_files: bool,
    ) {
        let mut flag: Option<&str> = None;
        let mut tried = 0;
        for word in args {
            if word.starts_with('-') {
                flag = (!word.contains('=')).then_some(word);
                continue;
            }
            let after = flag.take();
            if env_files && after.is_some_and(|flag| ENV_FILE_FLAGS.contains(&flag)) {
                continue;
            }
            tried += 1;
            if tried > MAX_CANDIDATES {
                break;
            }
            // Another flag that speaks of the environment may be given
            // credentials too.
            if tried > 1 || after.is_some_and(|flag| flag.contains("env")) {
                self.name_scripts(word, from);
            } else {
                let files = self.files(word, from);
                self.name(files);
            }
            if after.is_none() {
                return;
            }
        }
        let Some(input) = input else {
            return;
        };
        if tried > 0 {
            self.name_scripts(input, from);
        } else {
            let files = self.files(input, from);
            self.name(files);
        }
    }

    /// Every file `word` may be, seen from `from`.
    fn files(&self, word: &str, from: &[String]) -> Vec<(String, FileKind)> {
        if is_expanded(word) || is_env_name(word) {
            return Vec::new();
        }
        let placed = word.starts_with(['/', '~']).then(String::new);
        placed
            .iter()
            .chain(from)
            .map(|dir| join(dir, word))
            .filter_map(|path| (self.look)(&path).map(|kind| (path, kind)))
            .collect()
    }

    /// Name `word` where it is a script, and no other file.
    fn name_scripts(&mut self, word: &str, from: &[String]) {
        let mut files = self.files(word, from);
        files.retain(|(_, kind)| *kind == FileKind::Script);
        self.name(files);
    }

    fn name(&mut self, files: Vec<(String, FileKind)>) {
        for (path, _) in files {
            if !self.found.contains(&path) {
                self.found.push(path);
            }
        }
    }
}

/// What `words` start, past keywords, `NAME=value` words and the programs that
/// start another — and whether it may be a script by its bare name.
fn started(mut words: &[String]) -> (&[String], bool) {
    let mut file = false;
    while let Some((first, rest)) = words.split_first() {
        if KEYWORDS.contains(&first.as_str()) || is_assignment(first) {
            words = rest;
        } else if let Some((starter, rest)) = STARTERS
            .iter()
            .find_map(|starter| Some((starter, starter.started(words)?)))
        {
            words = rest;
            file = starter.file;
        } else {
            break;
        }
    }
    (words, file)
}

/// Where a `cd` with `args` leads from each of `from`: nowhere known when it
/// is given a variable or `-`.
fn moved(from: &[String], args: &[String]) -> Vec<String> {
    match args
        .iter()
        .find(|word| *word == "-" || !word.starts_with('-'))
    {
        None => vec!["~".to_string()],
        Some(to) if to == "-" || is_expanded(to) => Vec::new(),
        Some(to) if to.starts_with(['/', '~']) => vec![to.clone()],
        Some(to) => from.iter().map(|dir| join(dir, to)).collect(),
    }
}
