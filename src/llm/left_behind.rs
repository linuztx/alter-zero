//! What a `bash` command starts with `&` (`docs/tools/bash-tools.md`): a job
//! that nothing in it sees to ([`leaves_a_job`]), or — the `&` at its very
//! end — all of itself ([`without_last_ampersand`]). And what a `>(…)` starts,
//! which the shell does not wait for either ([`cuts_a_substitution`]).
//!
//! A job left behind stops with the command. The kernel hangs up the terminal
//! the moment the command's shell exits, which usually ends the job before the
//! monitor can look for one left running; the command's own words still say
//! there was one, and that is what tells the model its server is gone, or its
//! output cut short ([`note`]).
//!
//! Not bash's grammar, only enough of it to tell a lone `&` from one in a
//! quote, a comment, a heredoc, a URL in quotes or an arithmetic. The lexer
//! in `src/read_only/lex.rs` flags a `&` too, but knows no heredoc and no quote
//! inside a substitution: a miss there costs a call to the classifier, here
//! it would tell the model something untrue, or run a command another way
//! than it was written.

use std::borrow::Cow;

use super::tools::{REAPED_NOTE, SUBSTITUTION_NOTE};

/// What the model is told of what `command`, which has ended by itself,
/// started and did not wait for: a process (`server & …`), stopped with it,
/// and how to keep one running, or a `>(…)`, whose output may have been cut
/// off. The words of the command say so, but for a process that a script
/// started: that was `stranded`, found still running as the command ended.
pub(crate) fn note(command: &str, stranded: bool) -> Option<&'static str> {
    if leaves_a_job(command) {
        Some(REAPED_NOTE)
    } else if cuts_a_substitution(command) {
        Some(SUBSTITUTION_NOTE)
    } else {
        stranded.then_some(REAPED_NOTE)
    }
}

/// Does `command` leave a job running when it ends, by its words? Not when a
/// word after the job says that the command sees to it (`wait`, `kill`), nor
/// when one anywhere starts a session that outlives it (`setsid`) or cleans up
/// on the way out (`trap`): said of those, the note would be wrong, and one
/// left out costs only a hint. Nor under job control (`set -m`), whose jobs
/// the terminal does not hang up: one that has to stop is found running
/// ([`note`]'s `stranded`), and one set apart runs on.
fn leaves_a_job(command: &str) -> bool {
    let scan = Scan::of(command);
    scan.job && !scan.seen_to
}

/// Does `command` send output through a `>(…)` that nothing after it waits
/// for, by its words? The shell ends without what is in the parentheses, and
/// the hangup stops that before it has printed a line, or its last ones.
fn cuts_a_substitution(command: &str) -> bool {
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

/// A word with commands in the middle of it, which goes on after them:
/// `$(date)#1` holds no comment.
#[derive(Clone, Copy)]
struct Word {
    began: usize,
    /// How many heredocs the line had named by then: one that the commands
    /// name has its text among them, or none.
    heredocs: usize,
}

/// What is open around the character being read.
#[derive(Clone, Copy)]
enum Open {
    /// `"`: only an escape, an expansion and the closing quote count in it.
    Quote,
    /// `${`: the same, up to its `}`.
    Brace,
    /// `(`: commands again, up to its `)`.
    List,
    /// `$(`, `<(` or `>(`, the one `sent_through`: the same.
    Substitution { word: Word, sent_through: bool },
    /// A backtick: commands again, up to the next one.
    Tick(Word),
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
    /// Where the last operator's character ended: the next one may belong to
    /// it (`>&`), as it can't to one that was escaped (`\;&`).
    operator: Option<usize>,
    last: Option<Ampersand>,
    job: bool,
    seen_to: bool,
    /// The words of a `set` are being read.
    setting: bool,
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
            operator: None,
            last: None,
            job: false,
            seen_to: false,
            setting: false,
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
        let quoted = matches!(open, Some(Open::Quote | Open::Brace));
        let mut taken = 1;
        match text[self.at] {
            // A line continued on the next, in the middle of a word or not.
            b'\\' if next == Some(b'\n') => taken = 2,
            b'\\' => {
                self.begin_word();
                taken = 2;
            }
            b'"' => {
                self.begin_word();
                if matches!(open, Some(Open::Quote)) {
                    self.open.pop();
                } else {
                    self.open.push(Open::Quote);
                }
            }
            b'}' if matches!(open, Some(Open::Brace)) => {
                self.open.pop();
            }
            b'$' => {
                self.begin_word();
                match next {
                    // The shell's own id: a bracket or quote after it is one.
                    Some(b'$') => taken = 2,
                    Some(b'{') => {
                        self.open.push(Open::Brace);
                        taken = 2;
                    }
                    Some(b'[') => {
                        let end = self.closed(self.at + 1, b'[', b']');
                        taken = end.map_or(1, |end| end + 1 - self.at);
                    }
                    Some(b'(') => return self.substitution(),
                    Some(b'\'') if !quoted => {
                        self.at += 1;
                        return self.single_quotes(true);
                    }
                    _ => {}
                }
            }
            b'`' => {
                if let Some(Open::Tick(word)) = open {
                    self.operator();
                    self.resume(word);
                } else {
                    let word = self.interrupt();
                    self.open.push(Open::Tick(word));
                }
            }
            _ if quoted => {}
            b'\'' => return self.single_quotes(false),
            b'#' if self.word.is_none() => {
                // In backticks, up to the one that closes them at the most.
                let ticks = self.open.iter().any(|o| matches!(o, Open::Tick(_)));
                let rest = &self.command[self.at..];
                taken = rest
                    .find(|c| c == '\n' || (ticks && c == '`'))
                    .unwrap_or(rest.len());
            }
            b'<' | b'>' if next == Some(b'(') => return self.substitution(),
            b'(' => {
                self.operator();
                if let Some(end) = self.arithmetic() {
                    self.said = Some(end);
                    taken = end - self.at;
                } else {
                    self.open.push(Open::List);
                }
            }
            b')' => {
                self.operator();
                match open {
                    Some(Open::Substitution { word, sent_through }) => {
                        self.resume(word);
                        self.sent_through |= sent_through;
                    }
                    Some(Open::List) => {
                        self.open.pop();
                        self.said = Some(self.at + 1);
                    }
                    // A pattern's, in a `case`.
                    _ => self.said = Some(self.at + 1),
                }
            }
            b'<' if next == Some(b'<') => return self.heredoc(),
            b'&' => taken = self.ampersand(next),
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

    /// Commands begin at `self.at` in the middle of a word, or start one.
    fn interrupt(&mut self) -> Word {
        self.begin_word();
        self.said = None;
        Word {
            began: self.word.take().unwrap_or(self.at),
            heredocs: self.heredocs.len(),
        }
    }

    /// The commands in the middle of `word` end at `self.at`.
    fn resume(&mut self, word: Word) {
        self.open.pop();
        self.word = Some(word.began);
        self.heredocs.truncate(word.heredocs);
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
            Some("set") => self.setting = true,
            Some(option) if self.setting && turns_job_control_on(option) => self.seen_to = true,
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
        self.setting = false;
        self.last = None;
        self.operator = Some(self.at + 1);
        self.said.take()
    }

    /// The `&` at `self.at`, before `next`: how many characters it takes.
    fn ampersand(&mut self, next: Option<u8>) -> usize {
        let of = (self.operator == Some(self.at)).then(|| self.command.as_bytes()[self.at - 1]);
        let said = self.operator();
        match (of, next) {
            (_, Some(b'&')) => return 2,
            // `&>`, then `|&` and `;&`: one operator each.
            (_, Some(b'>')) | (Some(b'|' | b';'), _) => {}
            // `>&` and `<&`, too; a `-` after one, which closes, is a word
            // whatever follows it.
            (Some(b'>' | b'<'), _) => {
                let rest = &self.command[self.at + 1..];
                let word = rest.trim_start_matches([' ', '\t']);
                if word.starts_with('-') {
                    let taken = 2 + rest.len() - word.len();
                    self.said = Some(self.at + taken);
                    return taken;
                }
            }
            _ => {
                self.job = true;
                self.last = said.map(|said| Ampersand {
                    at: self.at,
                    said,
                    has_text: false,
                });
            }
        }
        1
    }

    /// The `$(`, `<(` or `>(` at `self.at`: commands until its `)`, or, after a
    /// `$`, an arithmetic.
    fn substitution(&mut self) {
        let kind = self.command.as_bytes()[self.at];
        let word = self.interrupt();
        self.at += 1;
        if let Some(end) = self.arithmetic().filter(|_| kind == b'$') {
            self.word = Some(word.began);
            self.at = end;
        } else {
            let sent_through = kind == b'>';
            self.open.push(Open::Substitution { word, sent_through });
            self.at += 1;
        }
    }

    /// Where the arithmetic ends that the `(` at `self.at` starts, whose `&`
    /// is an operator: `((` closed by a `))`, as bash tells it from a list.
    fn arithmetic(&self) -> Option<usize> {
        let text = self.command.as_bytes();
        let inner = self.at + 1;
        let end = (text.get(inner) == Some(&b'(')).then(|| self.closed(inner, b'(', b')'))??;
        (text.get(end + 1) == Some(&b')')).then_some(end + 2)
    }

    /// Where the bracket at `from` is closed.
    fn closed(&self, from: usize, opening: u8, closing: u8) -> Option<usize> {
        let mut depth = 0;
        for (at, byte) in self.command.bytes().enumerate().skip(from) {
            if byte == opening {
                depth += 1;
            } else if byte == closing {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
        }
        None
    }

    /// The `'` at `self.at` up to the one that closes it: in `$'…'` a
    /// backslash `escapes` one.
    fn single_quotes(&mut self, escapes: bool) {
        self.begin_word();
        let text = self.command.as_bytes();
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
        let mut end = String::new();
        let mut quote = None;
        let mut escaped = false;
        let length = named.find(|c| {
            if std::mem::take(&mut escaped) {
                end.push(c);
            } else if c == '\\' && quote != Some('\'') {
                escaped = true;
            } else if quote == Some(c) {
                quote = None;
            } else if quote.is_none() && matches!(c, '\'' | '"') {
                quote = Some(c);
            } else if quote.is_none() && " \t\n;|&<>()".contains(c) {
                return true;
            } else {
                end.push(c);
            }
            false
        });
        self.heredocs.push(Heredoc { end, tabs });
        self.at = self.command.len() - named.len() + length.unwrap_or(named.len());
        self.said = Some(self.at);
    }

    /// The line break at `self.at`, and the text of every heredoc the line
    /// named.
    fn line_break(&mut self) {
        self.end_word();
        self.setting = false;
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

/// Is `word`, of a `set`, `-m` alone or among other letters, or the name that
/// `-o` takes for it?
fn turns_job_control_on(word: &str) -> bool {
    word == "monitor" || (word.starts_with('-') && !word.starts_with("--") && word.contains('m'))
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
    fn an_escaped_character_is_no_half_of_an_operator() {
        for (command, launched) in [
            (
                r"find . -name '*.log' -exec ./pack {} \;&",
                r"find . -name '*.log' -exec ./pack {} \;",
            ),
            (r"echo a\>&", r"echo a\>"),
            (r"echo a\<&", r"echo a\<"),
            (r"echo a\|&", r"echo a\|"),
        ] {
            assert_eq!(
                without_last_ampersand(command).as_deref(),
                Some(launched),
                "{command}"
            );
        }
        assert!(leaves_a_job(r"find . -exec ./pack {} \;& echo started"));
    }

    #[test]
    fn a_word_goes_on_after_a_substitution_in_it() {
        for launched in [
            "sleep 1; echo $(date)#1",
            "sleep 1; echo `date`#1",
            "sleep 1; echo $((1 + 2))#1",
            "sleep 1; echo \"$(date)\"#1",
            "sleep 1; diff <(sort a)#1",
            "sleep 1; echo a$(date)b$(date)#1",
            "sleep 1; echo ${x:-$(date)#1}#1",
        ] {
            assert_eq!(
                without_last_ampersand(&format!("{launched} &")).as_deref(),
                Some(launched)
            );
        }
        // After a list in brackets a new word begins, and with it a comment.
        for ended in ["(sleep 1)# &", "((1 + 2))# &", "x=$(a) # &"] {
            assert_eq!(without_last_ampersand(ended), None, "{ended}");
        }
        assert!(
            leaves_a_job("./server & wait$(cat suffix)"),
            "`wait` is only the start of the word"
        );
    }

    #[test]
    fn a_comment_in_backticks_ends_with_them() {
        assert_eq!(
            without_last_ampersand("sleep 1; echo `date # now` &").as_deref(),
            Some("sleep 1; echo `date # now`")
        );
        assert_eq!(without_last_ampersand("echo `date # now &` # &"), None);
    }

    #[test]
    fn an_arithmetic_in_square_brackets_holds_no_operator() {
        assert_eq!(
            without_last_ampersand("echo $[1<<2]#1 $[a[1] & 3] &").as_deref(),
            Some("echo $[1<<2]#1 $[a[1] & 3]")
        );
        assert!(!leaves_a_job("echo $[6 & 3] \"$[6 & 3]\"; echo on"));
        assert!(
            leaves_a_job("echo $[ & echo on"),
            "never closed, so no arithmetic"
        );
    }

    #[test]
    fn a_descriptor_that_is_closed_ends_the_word_there() {
        for (command, launched) in [
            ("./server <&- >&- 2>&- &", "./server <&- >&- 2>&-"),
            ("./server <&-&", "./server <&-"),
            ("./server <& - &", "./server <& -"),
        ] {
            assert_eq!(
                without_last_ampersand(command).as_deref(),
                Some(launched),
                "{command}"
            );
        }
        assert_eq!(without_last_ampersand("./server <&-# &"), None);
        assert!(!leaves_a_job("./server <&-# & on"));
    }

    #[test]
    fn a_dollar_that_is_spoken_for_starts_no_escaped_quote() {
        for launched in [
            r"echo $$'\'",
            r"echo \$'\'",
            r"echo $'\''",
            r"echo $$$'\''",
            "echo \"$$(not a command\"",
        ] {
            assert_eq!(
                without_last_ampersand(&format!("{launched} &")).as_deref(),
                Some(launched)
            );
        }
    }

    #[test]
    fn a_heredoc_ends_at_the_whole_of_its_quoted_name() {
        for named in ["'END OF FILE'", "\"END OF FILE\"", r"END\ OF\ FILE"] {
            let script = format!("cat > run.sh <<{named}\nEND\n./server &\nEND OF FILE\nsh run.sh");
            assert!(!leaves_a_job(&script), "{script}");
            assert_eq!(
                without_last_ampersand(&format!("{script} &")).as_deref(),
                Some(script.as_str())
            );
        }
    }

    #[test]
    fn a_list_in_a_substitution_is_no_arithmetic() {
        assert!(cuts_a_substitution("make > >((cat; date))"));
        assert_eq!(
            without_last_ampersand("diff <((sort a) & (sort b)) &").as_deref(),
            Some("diff <((sort a) & (sort b))")
        );
    }

    #[test]
    fn a_heredoc_named_in_a_substitution_has_its_text_there() {
        for whole in ["cat <(cat <<EOF)", "cat $(cat <<EOF)", "cat `cat <<EOF`"] {
            // The next lines are commands, so the `&` does not end this one.
            assert_eq!(
                without_last_ampersand(&format!("{whole} &\necho on\nEOF")),
                None,
                "{whole}"
            );
        }
        assert_eq!(
            without_last_ampersand("cat <<A <(cat <<EOF) &\none &\nA").as_deref(),
            Some("cat <<A <(cat <<EOF) \none &\nA")
        );
        assert_eq!(
            without_last_ampersand("echo $(cat <<EOF\na &\nEOF\n)#1 &").as_deref(),
            Some("echo $(cat <<EOF\na &\nEOF\n)#1")
        );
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
            // In a process group of its own it is found, or runs on.
            "set -m; ./server </dev/null >log 2>&1 & echo ok",
            "set -eum\n./server & echo ok",
            "set -e -o monitor && ./server & echo ok",
        ] {
            assert!(!leaves_a_job(none), "{none}");
        }
        assert!(
            leaves_a_job("kill $OLD; ./server & curl localhost"),
            "what came before the job is no care of it"
        );
        for leaves in [
            "set -euo pipefail; ./server & echo ok",
            "set +m; ./server & echo ok",
            "set -e; ./server -m monitor & echo ok",
        ] {
            assert!(leaves_a_job(leaves), "{leaves}");
        }
    }
}
