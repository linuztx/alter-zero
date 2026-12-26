//! What a `bash` command starts with `&` (`docs/tools/bash-tools.md`): a job
//! that nothing in it sees to ([`leaves_a_job`]), or — the `&` at its very
//! end — all of itself ([`without_last_ampersand`]). And what a `>(…)` starts,
//! which the shell does not wait for either ([`cuts_a_substitution`]).
//!
//! A job left behind stops with the command. The kernel hangs up the terminal
//! the moment the command's shell exits, which usually ends the job before the
//! monitor can look for one left running; the command's own words still say
//! there was one, and that is what tells the model its server is gone
//! (`tools::REAPED_NOTE`), or its output cut short
//! (`tools::SUBSTITUTION_NOTE`).
//!
//! Not bash's grammar, only enough of it to tell a lone `&` from one in a
//! quote, a comment, a heredoc, a URL in quotes or an arithmetic. The lexer
//! in `src/read_only/lex.rs` flags a `&` too, but knows no heredoc and no quote
//! inside a substitution: a miss there costs a call to the classifier, here
//! it would tell the model something untrue, or run a command another way
//! than it was written.

use std::borrow::Cow;

/// Does `command` leave a job running when it ends, by its words? Not when a
/// word after the job says that the command sees to it (`wait`, `kill`), nor
/// when one anywhere starts a session that outlives it (`setsid`) or cleans up
/// on the way out (`trap`): said of those, the note would be wrong, and one
/// left out costs only a hint.
pub(super) fn leaves_a_job(command: &str) -> bool {
    let scan = Scan::of(command);
    scan.job && !scan.seen_to
}

/// Does `command` send output through a `>(…)` that nothing after it waits
/// for, by its words? The shell ends without what is in the parentheses, and
/// the hangup stops that before it has printed a line, or its last ones.
pub(super) fn cuts_a_substitution(command: &str) -> bool {
    command.contains(">(") && Scan::of(command).sent_through
}

/// `command` without the lone `&` that ends it, which asks for all of it to
/// run in the background — `None` for a command that ends otherwise: on a
/// comment, a quote or a heredoc whose last character is one, or a job in a
/// list still open (`(server &)`). Only comments may follow the `&`, and go
/// with it, or the text of a heredoc its line names, which stays.
pub(super) fn without_last_ampersand(command: &str) -> Option<Cow<'_, str>> {
    if !command.contains('&') {
        return None;
    }
    let scan = Scan::of(command);
    let last = scan.last.filter(|_| scan.open.is_empty())?;
    let launched = &command[..last.said];
    Some(if last.has_text {
        // A blank in its place: `<<EOF&# note` names `EOF`.
        Cow::Owned(format!("{launched} {}", &command[last.at + 1..]))
    } else {
        Cow::Borrowed(launched)
    })
}

/// What is open around the character being read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    /// `"`: only an escape, an expansion and the closing quote count in it.
    Quote,
    /// `${`: the same, up to its `}`.
    Brace,
    /// `(`, `$(`, `<(` or `>(`, the one `sent_through`: commands again, up to
    /// its `)`.
    Paren { sent_through: bool },
    /// A backtick: commands again, up to the next one.
    Tick,
}

/// A heredoc named on the line being read: its text starts on the next.
struct Heredoc {
    end: String,
    /// `<<-`: tabs before the end word are skipped.
    tabs: bool,
}

/// A lone `&` that nothing of the command has come after.
#[derive(Clone, Copy)]
struct Ampersand {
    at: usize,
    /// Where what it puts in the background ends.
    said: usize,
    /// The text of a heredoc has come after it.
    has_text: bool,
}

struct Scan<'a> {
    command: &'a str,
    at: usize,
    open: Vec<Open>,
    heredocs: Vec<Heredoc>,
    /// Where the word being read began, its quotes included.
    word: Option<usize>,
    /// Where the last word, or the bracket that closed a list, ended — `None`
    /// after an operator, with nothing yet for a `&` to put in the background.
    said: Option<usize>,
    last: Option<Ampersand>,
    job: bool,
    seen_to: bool,
    /// A `>(…)` has been read, and since then nothing that gives it time.
    sent_through: bool,
}

impl<'a> Scan<'a> {
    /// All of `command`, read.
    fn of(command: &'a str) -> Self {
        let mut scan = Self {
            command,
            at: 0,
            open: Vec::new(),
            heredocs: Vec::new(),
            word: None,
            said: None,
            last: None,
            job: false,
            seen_to: false,
            sent_through: false,
        };
        while scan.at < command.len() {
            scan.step();
        }
        scan.end_word();
        scan
    }

    /// Read one character, or one construct that holds no `&` of its own.
    fn step(&mut self) {
        let text = self.command.as_bytes();
        let next = text.get(self.at + 1).copied();
        let open = self.open.last().copied();
        let mut taken = 1;
        match text[self.at] {
            // A line continued on the next, in the middle of a word or not.
            b'\\' if next == Some(b'\n') => taken = 2,
            b'\\' => {
                self.begin_word();
                taken = 2;
            }
            b'"' if open == Some(Open::Quote) => {
                self.begin_word();
                self.open.pop();
            }
            b'"' => {
                self.begin_word();
                self.open.push(Open::Quote);
            }
            b'}' if open == Some(Open::Brace) => {
                self.open.pop();
            }
            b'$' if next == Some(b'{') => {
                self.begin_word();
                self.open.push(Open::Brace);
                taken = 2;
            }
            b'$' if next == Some(b'(') => {
                self.at += 1;
                return self.parenthesis();
            }
            b'`' => {
                self.operator();
                if open == Some(Open::Tick) {
                    self.open.pop();
                    self.said = Some(self.at + 1);
                } else {
                    self.open.push(Open::Tick);
                }
            }
            _ if matches!(open, Some(Open::Quote | Open::Brace)) => {}
            b'\'' => return self.single_quotes(),
            b'#' if self.word.is_none() => {
                let rest = &self.command[self.at..];
                taken = rest.find('\n').unwrap_or(rest.len());
            }
            b'(' => return self.parenthesis(),
            b')' => {
                self.operator();
                if let Some(Open::Paren { sent_through }) = open {
                    self.open.pop();
                    self.sent_through |= sent_through;
                }
                self.said = Some(self.at + 1);
            }
            b'<' if next == Some(b'<') => return self.heredoc(),
            b'&' => {
                let said = self.operator();
                match next {
                    Some(b'&') => taken = 2,
                    // `&>`, then `>&`, `<&`, `|&` and `;&`: one operator each.
                    Some(b'>') => {}
                    _ if self.at > 0 && matches!(text[self.at - 1], b'>' | b'<' | b'|' | b';') => {}
                    _ => {
                        self.job = true;
                        self.last = said.map(|said| Ampersand {
                            at: self.at,
                            said,
                            has_text: false,
                        });
                    }
                }
            }
            b'\n' => return self.line_break(),
            b' ' | b'\t' => self.end_word(),
            b';' | b'|' | b'<' | b'>' => {
                self.operator();
            }
            _ => self.begin_word(),
        }
        self.at += taken;
    }

    fn begin_word(&mut self) {
        self.last = None;
        self.word.get_or_insert(self.at);
    }

    /// The word being read ends before `self.at`.
    fn end_word(&mut self) {
        let Some(start) = self.word.take() else {
            return;
        };
        let end = self.at.min(self.command.len());
        self.said = Some(end);
        match self.command.get(start..end) {
            Some("setsid" | "trap") => self.seen_to = true,
            Some("wait") => {
                self.job = false;
                self.sent_through = false;
            }
            Some("fg" | "kill" | "pkill" | "killall") => self.job = false,
            Some("sleep") => self.sent_through = false,
            _ => {}
        }
    }

    /// An operator begins at `self.at`: what was [`said`](Self::said) before
    /// it, which nothing after it adds to.
    fn operator(&mut self) -> Option<usize> {
        self.end_word();
        self.last = None;
        self.said.take()
    }

    /// The `(` at `self.at`: commands until its `)`, or an arithmetic, whose
    /// `&` is an operator — `((` closed by a `))`, as bash tells the two apart.
    fn parenthesis(&mut self) {
        self.operator();
        let text = self.command.as_bytes();
        let mut depth = 0;
        let mut arithmetic = None;
        if text.get(self.at + 1) == Some(&b'(') {
            for (at, byte) in text.iter().enumerate().skip(self.at) {
                match byte {
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => continue,
                }
                if *byte == b')' && depth == 1 {
                    arithmetic = (text.get(at + 1) == Some(&b')')).then_some(at + 2);
                    break;
                }
            }
        }
        let sent_through = self.at > 0 && text[self.at - 1] == b'>';
        self.said = arithmetic;
        self.at = arithmetic.unwrap_or_else(|| {
            self.open.push(Open::Paren { sent_through });
            self.at + 1
        });
    }

    /// The `'` at `self.at` up to the one that closes it: in `$'…'` a
    /// backslash escapes one.
    fn single_quotes(&mut self) {
        self.begin_word();
        let text = self.command.as_bytes();
        let escapes = self.at > 0 && text[self.at - 1] == b'$';
        self.at += 1;
        while self.at < text.len() && text[self.at] != b'\'' {
            self.at += if escapes && text[self.at] == b'\\' {
                2
            } else {
                1
            };
        }
        self.at += 1;
    }

    /// The `<<` at `self.at` and the word that will end its text, quotes off
    /// — or a here-string, whose text is the word that follows.
    fn heredoc(&mut self) {
        self.operator();
        let rest = &self.command[self.at + 2..];
        if rest.starts_with('<') {
            self.at += 3;
            return;
        }
        let tabs = rest.starts_with('-');
        let named = rest[usize::from(tabs)..].trim_start_matches([' ', '\t']);
        let length = named
            .find([' ', '\t', '\n', ';', '|', '&', '<', '>', '(', ')'])
            .unwrap_or(named.len());
        self.heredocs.push(Heredoc {
            end: named[..length].replace(['\'', '"', '\\'], ""),
            tabs,
        });
        self.at = self.command.len() - named.len() + length;
        self.said = Some(self.at);
    }

    /// The line break at `self.at`, and the text of every heredoc the line
    /// named.
    fn line_break(&mut self) {
        self.end_word();
        self.said = None;
        if let Some(last) = &mut self.last {
            last.has_text |= !self.heredocs.is_empty();
        }
        let mut rest = &self.command[self.at + 1..];
        for heredoc in std::mem::take(&mut self.heredocs) {
            while !rest.is_empty() {
                let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
                rest = after;
                let line = if heredoc.tabs {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                if line == heredoc.end {
                    break;
                }
            }
        }
        self.at = self.command.len() - rest.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_left_running_is_known_by_the_commands_words() {
        for leaves in [
            "python3 -m http.server 8000 & sleep 1; curl localhost:8000",
            "npm run dev > /tmp/log 2>&1 &\nsleep 5\ncurl -s localhost:3000",
            "cd app && (npm start &) && curl localhost",
            "./server& curl localhost",
            "nohup ./worker >log 2>&1 & echo $!",
            "PID=$(./worker >/dev/null 2>&1 & echo $!); echo $PID",
            "make &>build.log & tail -n 1 build.log",
            // Unquoted, so the shell cuts the address at the `&`.
            "curl http://localhost/?a=1&b=2",
            "echo \"it's up\"; ./server & echo 'started & running'",
            "cat <<'EOF' > run.sh\nwait\nEOF\nsh run.sh & echo ok",
            "./a & # wait for it\necho on",
            "./a & echo \"wait\"",
        ] {
            assert!(leaves_a_job(leaves), "{leaves}");
        }
    }

    #[test]
    fn an_ampersand_that_starts_no_job_is_none() {
        for none in [
            "make && make test",
            "make > log 2>&1",
            "make &> log",
            "make &>> log",
            "cmd >& log",
            "cmd |& tee log",
            "case $1 in a) echo a ;& b) echo b ;; esac",
            "echo a\\&b",
            "echo 'a & b' \"c & d\"",
            "echo $'it\\'s & done'",
            "curl 'http://localhost/?a=1&b=2'",
            "x=\"$(curl -s \"http://localhost/?a=1&b=2\")\"",
            "echo \"`date '+%a & %b'`\"",
            "echo $((6 & 3)) $(( (a & b) | c ))",
            "(( flags & 4 )) && echo set",
            "echo \"${url//&/ and }\" ${q%%&*}",
            "echo hi # server & client",
            "echo $# & wait",
        ] {
            assert!(!leaves_a_job(none), "{none}");
        }
    }

    #[test]
    fn an_ampersand_in_a_file_being_written_is_none() {
        for none in [
            "cat > run.sh <<EOF\n./server &\nEOF\nchmod +x run.sh",
            "cat <<-'END'\n\ta & b\n\tEND\necho ok",
            "cat <<\"A\" <<B\n1 & 2\nA\n3 & 4\nB\necho ok",
            "git commit -m \"$(cat <<'EOF'\nFix it's & the rest\nEOF\n)\"",
            "cat <<EOF\nno end & none",
        ] {
            assert!(!leaves_a_job(none), "{none}");
        }
        assert!(leaves_a_job("grep x <<< 'a & b'\n./server & echo ok"));
    }

    #[test]
    fn output_sent_through_a_substitution_is_known_by_the_commands_words() {
        for cut in [
            "echo hi > >(cat)",
            "make > >(tee build.log) 2> >(tee errors.log >&2)",
            "make 2> >(grep -v warning >&2)",
            "exec > >(tee -a log) 2>&1; make",
            "tee >(md5sum) >(sha1sum) < image > /dev/null",
            "wait; echo hi > >(cat)",
            "echo hi > >(cat) # wait",
            "sleep 1; echo hi > >(sort -u)",
            "make > >(while read -r l; do sleep 1; echo \"$l\"; done)",
        ] {
            assert!(cuts_a_substitution(cut), "{cut}");
        }
        for whole in [
            "echo hi > >(cat); wait",
            "exec > >(tee log); make; sleep 1",
            "diff <(sort a) <(sort b)",
            "while read x; do echo $x; done < <(ls)",
            "echo 'a >(b)' \"c >(d)\" # >(e)",
            "cat > run.sh <<EOF\nexec > >(tee log)\nEOF",
            "echo $((a>(b))) $((3 >(2)))",
            "make > log",
            "(make) > log",
        ] {
            assert!(!cuts_a_substitution(whole), "{whole}");
        }
    }

    #[test]
    fn an_ampersand_that_ends_the_command_is_told_from_the_text_that_does() {
        for (command, launched) in [
            ("sleep 30 &", "sleep 30"),
            ("sleep 30&  ", "sleep 30"),
            ("sleep 30 & # run it", "sleep 30"),
            ("sleep 30 &\n# run it &\n", "sleep 30"),
            ("sleep 30 \\\n  &", "sleep 30"),
            ("yes > /dev/null 2>&1 &", "yes > /dev/null 2>&1"),
            ("(cd app && npm start) &", "(cd app && npm start)"),
            ("sleep 1 & sleep 2 &", "sleep 1 & sleep 2"),
            (
                "while :; do date; sleep 1; done &",
                "while :; do date; sleep 1; done",
            ),
            ("`which node` app.js `date` &", "`which node` app.js `date`"),
            (
                "PORT=$(cat port) ./server $((1 & 3)) &",
                "PORT=$(cat port) ./server $((1 & 3))",
            ),
            ("printf '世界' &", "printf '世界'"),
            ("echo '# text' &", "echo '# text'"),
            ("echo arg#text&", "echo arg#text"),
            (r"echo \& &", r"echo \&"),
            (r"echo \\&", r"echo \\"),
            (r"echo arg\   &", r"echo arg\ "),
            (
                "cat > s.py <<'EOF'\nprint('a & b')\nEOF\npython3 s.py &\n",
                "cat > s.py <<'EOF'\nprint('a & b')\nEOF\npython3 s.py",
            ),
            // The text a heredoc names comes after the `&`, and stays.
            (
                "python3 - <<'EOF' & # serve\nprint(1)\nEOF\n",
                "python3 - <<'EOF'  # serve\nprint(1)\nEOF\n",
            ),
        ] {
            assert_eq!(
                without_last_ampersand(command).as_deref(),
                Some(launched),
                "{command}"
            );
        }
    }

    #[test]
    fn an_ampersand_that_does_not_end_the_command_stays() {
        for kept in [
            "sleep 1",
            "make && make test",
            "printf ok # not a background job &",
            "printf ok\n# then two &",
            "printf ok # one & # two",
            "printf ok & echo done # &",
            "cat <<'END&'\nhello\nEND&",
            "cat <<EOF\na &\nEOF",
            "cat <<EOF\nno end &",
            "echo 'a &'",
            "echo \\&",
            "(sleep 1 &)",
            "{ sleep 1 & }",
            "if true; then sleep 1 & fi",
            // Not commands: for the shell to say so.
            "&",
            "a &&",
            "printf ok\n&",
            "printf ok |&",
            "printf ok > &",
            "read x < &",
            "cmd 2>&",
            "printf ok 2>& &",
            "printf 'unfinished &",
            "printf \"unfinished &",
            "echo $(sleep 1 &",
        ] {
            assert_eq!(without_last_ampersand(kept), None, "{kept}");
        }
    }

    #[test]
    fn a_job_the_command_sees_to_itself_is_none() {
        for none in [
            "./a & ./b & wait",
            "for i in 1 2 3; do job $i & done\nwait",
            "./server & PID=$!; curl localhost; kill $PID",
            "./server & sleep 1; pkill -f server",
            "stop() { kill $PID; }; trap stop EXIT; ./server & PID=$!; curl localhost",
            // In a session of its own it runs on.
            "setsid ./server & echo ok",
        ] {
            assert!(!leaves_a_job(none), "{none}");
        }
        assert!(
            leaves_a_job("kill $OLD; ./server & curl localhost"),
            "what came before the job is no care of it"
        );
    }
}
