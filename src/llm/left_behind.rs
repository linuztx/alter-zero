//! Does a `bash` command start a job with `&` that nothing in it sees to
//! (`docs/tools/bash-tools.md`)?
//!
//! Such a job stops with the command. The kernel hangs up the terminal the
//! moment the command's shell exits, which usually ends the job before the
//! monitor can look for one left running; the command's own words still say
//! there was one, and that is what tells the model its server is gone
//! (`tools::REAPED_NOTE`).
//!
//! Not bash's grammar, only enough of it to tell a lone `&` from one in a
//! quote, a comment, a heredoc, a URL in quotes or an arithmetic. The lexer
//! in `src/read_only/lex.rs` flags a `&` too, but knows no heredoc and no quote
//! inside a substitution: a miss there costs a call to the classifier, here
//! it would tell the model something untrue.

/// Does `command` leave a job running when it ends, by its words? Not when a
/// word after the job says that the command sees to it (`wait`, `kill`), nor
/// when one anywhere starts a session that outlives it (`setsid`) or cleans up
/// on the way out (`trap`): said of those, the note would be wrong, and one
/// left out costs only a hint.
pub(super) fn leaves_a_job(command: &str) -> bool {
    let mut scan = Scan {
        command,
        at: 0,
        open: Vec::new(),
        heredocs: Vec::new(),
        word: None,
        job: false,
        seen_to: false,
    };
    while scan.at < command.len() {
        scan.step();
    }
    scan.end_word();
    scan.job && !scan.seen_to
}

/// What is open around the character being read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    /// `"`: only an escape, an expansion and the closing quote count in it.
    Quote,
    /// `${`: the same, up to its `}`.
    Brace,
    /// `(`, `$(` or `<(`: commands again, up to its `)`.
    Paren,
    /// A backtick: commands again, up to the next one.
    Tick,
}

/// A heredoc named on the line being read: its text starts on the next.
struct Heredoc {
    end: String,
    /// `<<-`: tabs before the end word are skipped.
    tabs: bool,
}

struct Scan<'a> {
    command: &'a str,
    at: usize,
    open: Vec<Open>,
    heredocs: Vec<Heredoc>,
    /// Where the word being read began, its quotes included.
    word: Option<usize>,
    job: bool,
    seen_to: bool,
}

impl Scan<'_> {
    /// Read one character, or one construct that holds no `&` of its own.
    fn step(&mut self) {
        let text = self.command.as_bytes();
        let next = text.get(self.at + 1).copied();
        let open = self.open.last().copied();
        let mut taken = 1;
        match text[self.at] {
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
                self.end_word();
                if open == Some(Open::Tick) {
                    self.open.pop();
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
                self.end_word();
                if open == Some(Open::Paren) {
                    self.open.pop();
                }
            }
            b'<' if next == Some(b'<') => return self.heredoc(),
            b'&' => {
                self.end_word();
                match next {
                    Some(b'&') => taken = 2,
                    // `&>`, then `>&`, `<&`, `|&` and `;&`: one operator each.
                    Some(b'>') => {}
                    _ if self.at > 0 && matches!(text[self.at - 1], b'>' | b'<' | b'|' | b';') => {}
                    _ => self.job = true,
                }
            }
            b'\n' => return self.line_break(),
            b' ' | b'\t' | b';' | b'|' | b'<' | b'>' => self.end_word(),
            _ => self.begin_word(),
        }
        self.at += taken;
    }

    fn begin_word(&mut self) {
        self.word.get_or_insert(self.at);
    }

    /// The word being read ends before `self.at`.
    fn end_word(&mut self) {
        let end = self.at.min(self.command.len());
        let word = self
            .word
            .take()
            .and_then(|start| self.command.get(start..end));
        match word {
            Some("setsid" | "trap") => self.seen_to = true,
            Some("wait" | "fg" | "kill" | "pkill" | "killall") => self.job = false,
            _ => {}
        }
    }

    /// The `(` at `self.at`: commands until its `)`, or an arithmetic, whose
    /// `&` is an operator — `((` closed by a `))`, as bash tells the two apart.
    fn parenthesis(&mut self) {
        self.end_word();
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
        self.at = arithmetic.unwrap_or_else(|| {
            self.open.push(Open::Paren);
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
        self.end_word();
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
    }

    /// The line break at `self.at`, and the text of every heredoc the line
    /// named.
    fn line_break(&mut self) {
        self.end_word();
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
