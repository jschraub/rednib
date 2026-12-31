use rednib_core::alerts::Alerts;
use std::{
    io::Write,
    process::{Command, Stdio},
};

pub fn deliver(settings: &Alerts, text: String) {
    if settings.bell {
        let _ = std::io::stdout().write_all(b"\x07");
    }
    if !settings.desktop && settings.command.is_empty() {
        return;
    }
    let desktop = settings.desktop;
    let argv = settings.command.clone();
    std::thread::spawn(move || {
        let run = |cmd: &mut Command| {
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        };
        if desktop {
            #[cfg(target_os="macos")]
            run(Command::new("/usr/bin/osascript").args(["-e","on run argv\n display notification (item 1 of argv) with title \"RedNib\"\nend run","--",&text]));
            #[cfg(not(target_os = "macos"))]
            run(Command::new("notify-send").args(["--", "RedNib", &text]));
        }
        if let Some(program) = argv.first() {
            run(Command::new(program).args(&argv[1..]).arg(text));
        }
    });
}
