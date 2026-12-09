use super::*;
use crate::fsutil::testutil::TempDir;

fn launch() -> Launch {
    Launch {
        program: "kanata-gui-kde".to_owned(),
    }
}

#[test]
fn the_launch_is_the_program_and_the_autostart_flag() {
    assert_eq!(launch().argv(), ["kanata-gui-kde", "--autostart"]);
    assert_eq!(launch().exec(), "kanata-gui-kde --autostart");
}

#[test]
fn an_argument_with_reserved_characters_is_quoted_and_escaped() {
    let launch = Launch {
        program: "/opt/my apps/kanata \"gui\"$1%".to_owned(),
    };
    // quoted, with the quote and the dollar escaped, and each backslash doubled again by the value's own escaping
    assert_eq!(
        launch.exec(),
        "\"/opt/my apps/kanata \\\\\"gui\\\\\"\\\\$1%%\" --autostart"
    );
}

#[test]
fn the_entry_has_the_exec_and_reads_as_enabled() {
    let text = desktop_entry(&launch());
    assert!(text.starts_with("[Desktop Entry]\n"), "{text}");
    assert!(
        text.contains("\nExec=kanata-gui-kde --autostart\n"),
        "{text}"
    );
    assert!(text.contains("\nStartupNotify=false\n"), "{text}");
    assert!(text.contains("\nX-KDE-autostart-after=panel\n"), "{text}");
    assert!(is_enabled(&text));
}

#[test]
fn an_entry_the_user_switched_off_reads_as_disabled() {
    let text = desktop_entry(&launch());
    assert!(!is_enabled(&format!("{text}Hidden=true\n")));
    assert!(!is_enabled(&text.replace(
        "X-GNOME-Autostart-enabled=true",
        "X-GNOME-Autostart-enabled=false"
    )));
    // no Exec, or the keys of another group, are not an entry that starts anything
    assert!(!is_enabled("[Desktop Entry]\nType=Application\n"));
    assert!(!is_enabled("[Other]\nExec=x\n"));
    assert!(!is_enabled(""));
}

#[test]
fn enable_writes_the_file_and_disable_removes_it() {
    let dir = TempDir::new();
    let path = file_path(
        &dir.path().join("config/autostart"),
        "dev.marcosfarias.KanataGui.Kde",
    );
    assert!(path.ends_with("autostart/dev.marcosfarias.KanataGui.Kde.desktop"));
    assert!(!read(&path));

    enable(&path, &launch()).unwrap();
    assert!(read(&path));
    assert_eq!(fs::read_to_string(&path).unwrap(), desktop_entry(&launch()));

    // again is the same file
    enable(&path, &launch()).unwrap();
    assert!(read(&path));

    disable(&path).unwrap();
    assert!(!path.exists());
    assert!(!read(&path));
    // off already
    disable(&path).unwrap();
}

#[test]
fn the_flags_are_read_from_the_arguments() {
    assert_eq!(
        Start::from_args(["--autostart"]),
        Start {
            autostart: true,
            minimized: false
        }
    );
    assert_eq!(
        Start::from_args(["--minimized", "-platform", "offscreen"]),
        Start {
            autostart: false,
            minimized: true
        }
    );
    assert_eq!(Start::from_args(Vec::<String>::new()), Start::default());
    assert!(Start::from_args(["--autostart", "--minimized"]).tray_only());
    assert!(!Start::default().tray_only());
}

#[test]
fn the_window_stays_hidden_at_the_start_only_with_a_tray_host() {
    let autostart = Start::from_args(["--autostart"]);
    let minimized = Start::from_args(["--minimized"]);
    assert_eq!(start_window(autostart, true), StartWindow::Hidden);
    assert_eq!(start_window(minimized, true), StartWindow::Hidden);
    // no host: the window shows, however the run was started
    assert_eq!(start_window(autostart, false), StartWindow::Show);
    assert_eq!(start_window(minimized, false), StartWindow::Show);
    // a plain launch always shows
    assert_eq!(start_window(Start::default(), true), StartWindow::Show);
    assert_eq!(start_window(Start::default(), false), StartWindow::Show);
}

#[test]
fn closing_hides_the_window_only_with_a_tray_host() {
    assert_eq!(on_close(true), Close::Hide);
    assert_eq!(on_close(false), Close::Quit);
}
