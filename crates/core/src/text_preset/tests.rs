use super::*;

#[test]
fn a_plain_config_has_no_danger() {
    assert_eq!(dangers(STARTER), []);
    assert_eq!(dangers(""), []);
    assert_eq!(
        dangers("(defsrc a b)\n(deflayer base (tap-hold 200 200 a b) c)"),
        []
    );
}

#[test]
fn the_option_and_the_action_are_told_apart() {
    assert_eq!(
        dangers("(defcfg danger-enable-cmd yes)"),
        [Danger::EnableCmd]
    );
    assert_eq!(dangers("(defalias x (cmd /usr/bin/true))"), [Danger::Cmd]);
    assert_eq!(
        dangers("(defcfg danger-enable-cmd yes)\n(defalias x (cmd-log info error echo))"),
        [Danger::EnableCmd, Danger::Cmd]
    );
}

#[test]
fn each_action_that_runs_a_program_is_found() {
    for word in CMD_WORDS {
        assert_eq!(dangers(&format!("(defalias x ({word} a))")), [Danger::Cmd]);
    }
}

#[test]
fn a_danger_is_listed_once() {
    assert_eq!(dangers("(cmd a) (cmd b)\n(cmd c)"), [Danger::Cmd]);
}

#[test]
fn comments_and_strings_are_not_read() {
    assert_eq!(dangers(";; (cmd a)\n(defsrc a)"), []);
    assert_eq!(dangers("#| (danger-enable-cmd yes) |# (defsrc a)"), []);
    assert_eq!(dangers("(macro \"cmd\")"), []);
    // a comment ends where it ends: what follows is read
    assert_eq!(dangers(";; a\n(cmd a)"), [Danger::Cmd]);
    assert_eq!(dangers("#| a |#(cmd a)"), [Danger::Cmd]);
    // an unclosed block comment or string reaches the end
    assert_eq!(dangers("#| (cmd a)"), []);
    assert_eq!(dangers("(macro \"(cmd a)"), []);
}

#[test]
fn a_string_has_no_escapes_as_in_kanatas_reader() {
    // the backslash does not keep the quote in the string: the string is `a \`, and cmd is a word
    assert_eq!(dangers("(macro \"a \\\" cmd\")"), [Danger::Cmd]);
    // a string ends at the end of its line, so the next line is read
    assert_eq!(dangers("(macro \"a\n(cmd b)"), [Danger::Cmd]);
}

#[test]
fn a_block_comment_does_not_nest() {
    assert_eq!(dangers("#| a #| b |# (cmd c) |#"), [Danger::Cmd]);
    assert_eq!(dangers("#| a #| (cmd b) |# c |#"), []);
    // `#|#` does not close itself
    assert_eq!(dangers("#|# (cmd a) |#"), []);
}

#[test]
fn a_raw_string_runs_to_its_closing_mark() {
    assert_eq!(dangers("(macro r#\"(cmd a)\"#)"), []);
    assert_eq!(dangers("(macro r#\"a \" (cmd b)\"#)"), []);
    assert_eq!(dangers("(macro r#\"a\"# (cmd b))"), [Danger::Cmd]);
    // an `r` that does not open a raw string is a word's letter
    assert_eq!(dangers("(r (cmd a))"), [Danger::Cmd]);
}

#[test]
fn comment_marks_inside_a_word_are_plain_characters() {
    // `a;;` is a word, so the cmd after it is read
    assert_eq!(dangers("(a;;(cmd x))"), [Danger::Cmd]);
    assert_eq!(dangers("(a#|(cmd x)|#)"), [Danger::Cmd]);
    // a single semicolon starts a word
    assert_eq!(dangers("(; (cmd x))"), [Danger::Cmd]);
    // a quote ends a word
    assert_eq!(dangers("(cmd\"x\")"), [Danger::Cmd]);
}

#[test]
fn only_the_whole_word_counts() {
    assert_eq!(dangers("(defalias cmdx (layer-switch cmd2))"), []);
    assert_eq!(dangers("(defalias x-cmd a)"), []);
    assert_eq!(dangers("cmd"), [Danger::Cmd]);
    assert_eq!(dangers("(cmd)"), [Danger::Cmd]);
}

#[test]
fn text_with_other_letters_is_read_without_a_panic() {
    assert_eq!(dangers("(defalias é (cmd ü))"), [Danger::Cmd]);
    assert_eq!(dangers("é;;ü"), []);
}

#[test]
fn a_danger_names_its_word() {
    assert_eq!(Danger::EnableCmd.word(), "danger-enable-cmd");
    assert_eq!(Danger::Cmd.word(), "cmd");
}

#[test]
fn include_is_the_action_when_it_heads_a_list() {
    assert!(includes("(include other.kbd)"));
    assert!(includes("(defsrc a)\n(  include \"other.kbd\")"));
    // only whitespace and comments between the parenthesis and the word
    assert!(includes("( ;; why\n include other.kbd)"));
    assert!(includes("(#| why |# include other.kbd)"));
    // a name that is the word is not the action
    assert!(!includes("(defalias include a)"));
    assert!(!includes("(deflayer include a b)"));
    assert!(!includes("(defsrc a) include"));
}

#[test]
fn include_hidden_from_kanatas_reader_is_not_found() {
    assert!(!includes(";; (include x)\n(defsrc a)"));
    assert!(!includes("#| (include x) |# (defsrc a)"));
    assert!(!includes("(macro r#\"(include x)\"#)"));
    assert!(!includes("(macro \"(include x)\")"));
    // an unclosed block comment reaches the end
    assert!(!includes("#| (include x)"));
    // a string that is not closed ends with its line, so the next line is read
    assert!(includes("(macro \"oops\n(include x)"));
}
