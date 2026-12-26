//! What a program's last words say, where nothing else can tell whether it
//! waits: does it ask something, or is it getting on with something?
//! (`docs/tools/interactive-shell.md`, *A question on a line of its own*)
//!
//! Most prompts leave the cursor behind their text, and that alone tells
//! them from output (`pty::session`). Others end the line first:
//! `print("Continue? [y/N]")` and then `input()`, `echo "Enter your name:"`
//! and then `read name`. The cursor is then where any line of log leaves it.
//! And work leaves a line open too: `checking for gcc... `. The kernel still
//! sees the read, or the work — where it can be asked; behind `sudo`, `ssh`
//! or `docker run -it`, and off Linux, the words are all there is.
//!
//! So this reads them, for a program that has gone quiet. [`asks`] knows a
//! question by its mark, a choice that offers a *no* (`[y/N]`, `(yes/no)`), a
//! line asking for something to be entered, and `Press any key…`. It is meant
//! to be wrong about a log line rarely, and a question it misses is reported
//! as it always was: still running, with the words there to read.
//! [`under_way`] knows work by an ellipsis, a measure of how far it is or a
//! spinner, and leaves every other open line the prompt it looks like.

/// The longest line taken for a question, in characters: a paragraph that
/// happens to end in `?` is output.
const QUESTION_MAX: usize = 400;

/// The most choices looked past for the question above them.
const CHOICES_MAX: usize = 20;

/// The shortest run of one character that is a bar: Gradle's `<====--->`.
const BAR_MIN: usize = 4;

/// How many of the lines above the cursor are worth handing [`asks`]: the
/// choices under a question, and a few blank lines among them.
pub const LOOK_BACK: usize = CHOICES_MAX + 4;

/// What a line asks for an answer with: after `please`, or as its first word.
const REQUESTS: [&str; 9] = [
    "enter", "type", "input", "choose", "select", "pick", "provide", "specify", "paste",
];

/// What a request with no colon after it goes on to: `Type 'yes' to
/// continue`, `Choose an option`.
const CONSENTS: [&str; 6] = [
    "confirm", "continue", "proceed", "accept", "agree", "approve",
];
const ONE_OF: [&str; 7] = ["a", "an", "one", "the", "from", "your", "which"];

/// What a line that ends in a colon asks for by name.
const ASKED_FOR: [&str; 20] = [
    "password",
    "passphrase",
    "passcode",
    "username",
    "login",
    "pin",
    "otp",
    "name",
    "email",
    "answer",
    "choice",
    "selection",
    "number",
    "guess",
    "age",
    "amount",
    "token",
    "code",
    "key",
    "address",
];

/// The first of them name what is asked for wherever they lead a line, too:
/// `Password for 'https://…':`.
const CREDENTIALS: usize = 5;

/// *No*, as a choice offers it.
const NO: [&str; 8] = ["n", "no", "non", "nein", "nee", "nej", "não", "нет"];

/// Do the lines above the cursor, the latest first, end in a question — the
/// last one printed, or the one above the choices it lists?
#[must_use]
pub fn asks<'a>(lines: impl IntoIterator<Item = &'a str>) -> bool {
    lines
        .into_iter()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(CHOICES_MAX + 1)
        .find(|line| is_question(line) || !is_choice(line))
        .is_some_and(is_question)
}

/// Does `line`, left open at the cursor, say that the program is getting on
/// with something — by an ellipsis after its words (`checking for gcc... `),
/// a measure of how far it is (`45% (450/1000)`, `[====>   ] 12/25`), or a
/// spinner's frame before them? Never a line that asks (`Press any key to
/// continue...`), and never a REPL's bare `... `.
#[must_use]
pub fn under_way(line: &str) -> bool {
    let line = line.trim();
    if asks_openly(line) {
        return false;
    }
    let spinner = line.starts_with(|c| ('\u{2801}'..='\u{28ff}').contains(&c));
    let ellipsis = line.ends_with("...") || line.ends_with('…');
    (ellipsis && line.contains(char::is_alphabetic)) || spinner || has_bar(line) || measures(line)
}

/// Does a trimmed `line` with the cursor at its end ask, in more ways than one
/// that ended would ([`is_question`])? `What is your name... `, `Password...`
/// and `Waiting for your command...` end as work does.
fn asks_openly(line: &str) -> bool {
    let all = words(line);
    let first = all.first().map_or("", String::as_str);
    let last = all.last().map_or("", String::as_str);
    is_question(line)
        || matches!(
            first,
            "what" | "which" | "who" | "whose" | "where" | "when" | "why" | "how"
        )
        || ASKED_FOR.contains(&last)
        || (first == "waiting"
            && matches!(last, "input" | "key" | "keypress" | "command" | "commands"))
}

/// Does `line` say how far something is: a percentage beside a count
/// (`45% (450/1000)`), what it is busy with (apt's `0% [Working]`) or a rate
/// (`45%  1.20MB/s`)? A percentage alone may be a pager's (`--More--(45%)`) or
/// a battery's in a shell's prompt.
fn measures(line: &str) -> bool {
    let mut after = None;
    for (at, _) in line.match_indices('%') {
        let before = line[..at].trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        let number = &line[before.len()..at];
        // Its own word, or a bar's (`[ 45%]`). Chinese and Japanese put no
        // space ahead of a number: `进度45%`.
        let word = before
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '[' | '(') || !c.is_ascii());
        if word && number.parse::<f64>().is_ok_and(|n| n <= 100.0) {
            after = Some(line[at + 1..].trim_start());
            break;
        }
    }
    let Some(after) = after else {
        return false;
    };
    let count = after
        .strip_prefix('(')
        .and_then(|text| text.split_once(')'))
        .and_then(|(count, _)| count.split_once('/'))
        .is_some_and(|(done, of)| is_number(done) && is_number(of));
    count
        || (after.starts_with('[') && after.ends_with(']'))
        || line
            .split_whitespace()
            .any(|word| word.trim_end_matches([',', ']', ')']).ends_with("B/s"))
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Does `line` draw a bar — a run of one bar character (`#####`, `━━━━`,
/// `████`), or a bracketed one filling from the left (`[===>    ]`)?
fn has_bar(line: &str) -> bool {
    let mut run = 0;
    let mut last = None;
    for c in line.chars() {
        run = if last == Some(c) { run + 1 } else { 1 };
        last = Some(c);
        if run >= BAR_MIN && matches!(c, '#' | '=' | '━' | '█' | '▓' | '▒' | '░') {
            return true;
        }
    }
    let Some((_, inside)) = line.split_once('[') else {
        return false;
    };
    inside.split_once(']').is_some_and(|(bar, _)| {
        bar.chars().count() > BAR_MIN
            && bar
                .chars()
                .all(|c| matches!(c, ' ' | '=' | '>' | '#' | '-' | '.'))
    })
}

/// Does a trimmed `line` ask for something?
fn is_question(line: &str) -> bool {
    if line.chars().nth(QUESTION_MAX).is_some() {
        return false;
    }
    // `Pick a number >` prompts; `--output <file>` closes what it opened.
    let arrow = !last_word(line).contains('<');
    let mark = |c: char| matches!(c, '?' | '？' | '؟');
    let end =
        |c: char| c.is_whitespace() || matches!(c, ':' | '：' | '.' | '…') || (c == '>' && arrow);
    // The choice it closes on, bracketed or its last word: `[y/N]`, `y/n`.
    let bare = line.trim_end_matches(|c| mark(c) || end(c));
    let choice = trailing_group(bare).map_or_else(|| last_word(bare), |(_, group)| group);
    if offers_no(choice) {
        return true;
    }
    // What it says before the default it may show: `Name [root]:`.
    let text = line.trim_end_matches(end);
    let text = trailing_group(text).map_or(text, |(text, _)| text.trim_end_matches(end));
    let all = words(line);
    if text.ends_with(mark)
        && text.contains(char::is_alphabetic)
        && !last_word(text).contains("://")
        && !hints(&all)
    {
        return true;
    }
    requests(&all) || waits_for_a_key(&all) || {
        let first = all.first().map_or("", String::as_str);
        let named = words(text);
        line.ends_with(|c| matches!(c, ':' | '：') || (c == '>' && arrow))
            && (names_a_request(first, all.len())
                || ASKED_FOR[..CREDENTIALS].contains(&first)
                || named
                    .last()
                    .is_some_and(|last| ASKED_FOR.contains(&last.as_str())))
    }
}

/// Is it a tip put as a question — `Did you mean 'status'?`?
fn hints(words: &[String]) -> bool {
    words.windows(3).any(|said| {
        said[0] == "did" && said[1] == "you" && matches!(&*said[2], "mean" | "forget" | "know")
    })
}

/// Does `first` make a line of `words` words that ends in a colon a request?
/// `Input` and `Type` head a list as often (`Input options:`), so they do
/// alone.
fn names_a_request(first: &str, words: usize) -> bool {
    REQUESTS.contains(&first) && (words == 1 || !matches!(first, "input" | "type"))
}

/// Is it a request whatever it ends in — `Enter your name`, `please choose…`,
/// `Type 'yes' to continue`, `Select an option`?
fn requests(words: &[String]) -> bool {
    let request = |word: &String| REQUESTS.contains(&word.as_str());
    if words
        .windows(2)
        .any(|pair| pair[0] == "please" && request(&pair[1]))
    {
        return true;
    }
    let [first, rest @ ..] = words else {
        return false;
    };
    match first.as_str() {
        "enter" => true,
        "type" | "input" | "choose" | "select" | "pick" => {
            rest.first()
                .is_some_and(|second| ONE_OF.contains(&second.as_str()))
                || rest.iter().any(|word| CONSENTS.contains(&word.as_str()))
        }
        _ => false,
    }
}

/// Does it say to press Enter, or any key? Not a key of its own (`press h +
/// enter to show help`, `Press Ctrl+C to quit`): that is what a server at
/// work says it takes.
fn waits_for_a_key(words: &[String]) -> bool {
    words.iter().enumerate().any(|(at, word)| {
        if !matches!(word.as_str(), "press" | "hit" | "strike" | "push" | "tap") {
            return false;
        }
        let mut key = words[at + 1..]
            .iter()
            .map(String::as_str)
            .skip_while(|word| *word == "the");
        match key.next() {
            Some("enter" | "return") => true,
            Some("any") => key.next() == Some("key"),
            _ => false,
        }
    })
}

/// Do the options of `group` (`y/N`, `y or n`, `yes/no/[fingerprint]`) offer
/// a *no* and something else to say? `n/a` offers nothing.
fn offers_no(group: &str) -> bool {
    let options: Vec<String> = group
        .to_lowercase()
        .replace(" or ", "/")
        .split(['/', '|', ','])
        .map(|option| {
            option
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_string()
        })
        .collect();
    let no = |option: &str| NO.contains(&option);
    options.iter().any(|option| no(option))
        && options
            .iter()
            .any(|option| !no(option) && option != "a" && option.starts_with(char::is_alphabetic))
}

/// A line's text and the bracketed group it ends in, brackets inside it and
/// all: `Overwrite?` and `y/N` of `Overwrite? [y/N]`.
fn trailing_group(line: &str) -> Option<(&str, &str)> {
    let inside = line.strip_suffix([')', ']'])?;
    let mut open = 1usize;
    for (at, c) in inside.char_indices().rev() {
        match c {
            ')' | ']' => open += 1,
            '(' | '[' => open -= 1,
            _ => {}
        }
        if open == 0 {
            return Some((line[..at].trim_end(), &inside[at + 1..]));
        }
    }
    None
}

/// Is `line` one of a list — `1) Staging`, `[2] No`, `- production`?
fn is_choice(line: &str) -> bool {
    if let Some(rest) = line.strip_prefix(['-', '*', '•']) {
        return rest.starts_with(' ');
    }
    let line = line.strip_prefix(['(', '[']).unwrap_or(line);
    let Some((label, rest)) = line.split_once([')', ']', '.', ':']) else {
        return false;
    };
    let number = (1..=3).contains(&label.len()) && label.bytes().all(|b| b.is_ascii_digit());
    let letter = label.len() == 1 && label.bytes().all(|b| b.is_ascii_alphabetic());
    (number || letter) && rest.chars().next().is_none_or(char::is_whitespace)
}

/// The last word of `text` as it stands, punctuation and all.
fn last_word(text: &str) -> &str {
    text.split_whitespace().next_back().unwrap_or("")
}

/// The words of `text`, in lower case.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_known_by_its_words() {
        for line in [
            "Continue?",
            "Do you want to continue? [Y/n]",
            "Overwrite build/index.html? (y or n)",
            "Are you sure you want to continue connecting (yes/no/[fingerprint])?",
            "Proceed ([y]/n)?",
            "Is this ok [y/d/N]:",
            "Remove all of it, y/n",
            "Weiter? [J/n]",
            "Continuer (o/n) :",
            "¿Desea continuar? (s/n)",
            "続けますか？",
            "Use another port? (default: yes)",
            "Enter your name:",
            "Enter your name",
            "Enter a number between 1 and 10",
            "> Enter port [8080]:",
            "Please enter the path to your project:",
            "Please choose an option",
            "Invalid answer, please type yes or no",
            "Select environment:",
            "Input:",
            "Input a number:",
            "Type your message:",
            "Pick a number >",
            "Did you mean 'status'? [y/N]",
            "Name [root]:",
            "Your answer:",
            "First number:",
            "Username for 'https://github.com':",
            "Password:",
            "Verification code:",
            "Type 'yes' to continue",
            "Type DELETE to confirm.",
            "Press any key to continue . . .",
            "Press Enter to continue...",
            "Press [ENTER] to continue or Ctrl-c to cancel.",
            "Press RETURN/ENTER to continue or any other key to abort:",
            "-- hit return for more --",
        ] {
            assert!(asks([line]), "{line:?}");
        }
    }

    #[test]
    fn a_line_of_output_is_no_question() {
        for line in [
            "",
            "y",
            "?",
            "Compiling serde v1.0.219",
            "Building [=====>    ] (12/25)",
            "Listening on http://localhost:3000",
            "  ➜  press h + enter to show help",
            "Press Ctrl+C to quit",
            "Hit CTRL-C to stop the server",
            "[nodemon] to restart at any time, enter `rs`",
            "Type 'help' for a list of commands.",
            "Watching for file changes.",
            "Fetching https://example.com/search?",
            "Entering directory '/tmp'",
            "Installing dependencies:",
            "* What went wrong:",
            "Results:",
            "Content type:",
            "Invalid input:",
            "Exit code: 0",
            "Status: (n/a)",
            "Mounted /data (rw/ro)",
            "Selecting previously unselected package libfoo.",
            "Please wait...",
            // Found by reading what the programs of a machine print.
            "--strip-unneeded-symbol <name>",
            "Specify a directory to prepend to the paths of object files.",
            "Input options:",
            "Type definitions:",
            "error: unknown command 'stauts'. Did you mean 'status'?",
            "warning: unknown argument; did you mean '-help'? [-Wunknown-argument]",
            "Did you know?",
        ] {
            assert!(!asks([line]), "{line:?}");
        }
        let long = format!("{} ok?", "lorem ipsum ".repeat(60));
        assert!(!asks([long.as_str()]), "a paragraph of output");
        assert!(!asks([]), "nothing printed");
    }

    #[test]
    fn a_line_left_open_over_work_says_so() {
        for line in [
            "Working... ",
            "Compiling foo…",
            "checking for gcc... ",
            "Reading package lists... ",
            "(Reading database ... ",
            "Unpacking libfoo (1.2-3) ...",
            "HTTP request sent, awaiting response... ",
            "Waiting for the database to come up....",
            "Waiting for user service... ",
            "0% [Working]",
            "12% [3 Packages 2,345 kB/5,000 kB 47%]",
            "<====---> 0% EXECUTING [0s]",
            "Receiving objects:   0% (1/1000)",
            "Receiving objects:  45% (450/1000), 1.20 MiB | 500.00 KiB/s",
            // Chinese puts no space ahead of a number.
            "进度45% (1/2)",
            "下载：45% (450/1000)",
            " 45%|████▌     | 45/100 [00:10<00:12,  4.50it/s]",
            "foo.tar.gz   45%[====>      ]   1.20M   500KB/s    eta 3s    ",
            "######################                     45.0%",
            "    ━━━━━━━━━━━━━━━━ 45.0/100.0 MB 5.2 MB/s eta 0:00:11",
            "  1,234,567  45%    1.20MB/s    0:00:03  ",
            "    Building [=======>          ] 12/25: serde",
            "    Building [                  ] 0/25: serde",
            "⠋ Installing dependencies",
        ] {
            assert!(under_way(line), "{line:?}");
        }
    }

    #[test]
    fn a_prompt_is_not_work_under_way() {
        for line in [
            "",
            ">>> ",
            "... ",
            "   ...: ",
            "   ...> ",
            "In [1]: ",
            "irb(main):001:0> ",
            "postgres=# ",
            "root@host:/var/log# ",
            "~/src ❯ ",
            "[85%] me@host:~$ ",
            "me@host 45% ",
            "电量45% ",
            "--More--(45%)",
            "/etc/services lines 1-40/300 12%",
            "notes.txt 45%",
            "(END)",
            "Name: ",
            "Do you want to continue? [Y/n] ",
            "Use 80% of the memory? ",
            "Use 80% (40/50) of the memory? [y/N] ",
            "Discount in %: ",
            "Press any key to continue...",
            "Press Enter to continue . . . ",
            "Hit return for more...",
            "Enter a value... ",
            "Please type your message... ",
            "What is your name... ",
            "Password... ",
            "Waiting for input... ",
            "Waiting for your command... ",
            "Pick one [ ] a [x] b: ",
        ] {
            assert!(!under_way(line), "{line:?}");
        }
    }

    #[test]
    fn the_choices_under_a_question_belong_to_it() {
        // What a script prints before `read choice`, the latest line first.
        assert!(asks([
            "3) Quit",
            "2) Staging",
            "1) Production",
            "Deploy where?"
        ]));
        assert!(asks([
            "  - staging",
            "  - production",
            "Select environment:"
        ]));
        assert!(asks(["[2] No", "[1] Yes", "", "Remove it?"]));
        assert!(!asks(["2. npm run dev", "1. cd my-app", "Next steps:"]));
        assert!(
            !asks(["2. npm run dev", "1. cd my-app"]),
            "a list of nothing asked"
        );
        assert!(
            !asks(["Starting…", "Deploy where?"]),
            "answered, or passed over: the program went on"
        );
    }

    #[test]
    fn blank_lines_under_a_question_do_not_hide_it() {
        assert!(asks(["", "  ", "Continue? [y/N]"]));
        assert!(!asks(["", "Done.", "Continue? [y/N]"]));
    }
}
