//! Does a program ask something on a line of its own?
//! (`docs/tools/interactive-shell.md`, *A question on a line of its own*)
//!
//! Most prompts leave the cursor behind their text, and that alone tells
//! them from output (`pty::session`). Others end the line first:
//! `print("Continue? [y/N]")` and then `input()`, `echo "Enter your name:"`
//! and then `read name`. The cursor is then where any line of log leaves it.
//! The kernel still sees the read — where it can be asked; behind `sudo`,
//! `ssh` or `docker run -it`, and off Linux, the words are all there is.
//!
//! So this reads them, for a program that has gone quiet and that nothing
//! says is at work. It knows a question by its mark, a choice that offers a
//! *no* (`[y/N]`, `(yes/no)`), a line asking for something to be entered,
//! and `Press any key…`. It is meant to be wrong about a log line rarely, and
//! a question it misses is reported as it always was: still running, with
//! the words there to read.

/// The longest line taken for a question, in characters: a paragraph that
/// happens to end in `?` is output.
const QUESTION_MAX: usize = 400;

/// The most choices looked past for the question above them.
const CHOICES_MAX: usize = 20;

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
