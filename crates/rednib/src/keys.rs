use crate::controls::{Binding, Command, bindings};
use rednib_app::App;
use rednib_core::{Action, Pane};
use rednib_infra::settings::{Keyboard, Overrides, Preset, Shortcuts};

pub struct Keymap {
    inbox: Vec<Binding>,
    repositories: Vec<Binding>,
    files: Vec<Binding>,
    code: Vec<Binding>,
    pub vim: bool,
}

impl Keymap {
    pub fn resolve(settings: &Keyboard) -> Result<Self, String> {
        Self::custom(settings, &Shortcuts::default())
    }
    pub fn custom(settings: &Keyboard, shortcuts: &Shortcuts) -> Result<Self, String> {
        Ok(Self {
            inbox: resolve(settings, &settings.inbox, shortcuts, "Inbox")?,
            repositories: resolve(settings, &settings.inbox, shortcuts, "Repositories")?,
            files: resolve(settings, &settings.files, shortcuts, "Files")?,
            code: resolve(settings, &settings.code, shortcuts, "Code")?,
            vim: settings.preset == Preset::Vim,
        })
    }

    pub fn for_view(&self, app: &App, repositories: bool) -> &[Binding] {
        match app.state.review.as_ref().map(|v| v.focus) {
            None if repositories => &self.repositories,
            None => &self.inbox,
            Some(Pane::Files) => &self.files,
            Some(Pane::Code) => &self.code,
        }
    }
}

fn resolve(
    settings: &Keyboard,
    local: &Overrides,
    shortcuts: &Shortcuts,
    scope: &str,
) -> Result<Vec<Binding>, String> {
    let repositories = scope == "Repositories";
    let inbox = repositories || scope == "Inbox";
    let mut entries = bindings(inbox, repositories);
    if settings.preset == Preset::Vim {
        for b in &mut entries {
            let alternate = match b.command {
                Command::Review(Action::Up) => "k",
                Command::Review(Action::Down) => "j",
                Command::LeftPane => "h",
                Command::Review(Action::Right) => "l",
                Command::Review(Action::Back) => {
                    b.keys.push("b".into());
                    continue;
                }
                _ => continue,
            };
            b.keys.insert(0, alternate.to_owned());
        }
    }
    // Preserve pre-existing bindings that already use the new default.
    if !inbox
        && !settings
            .bindings
            .values()
            .chain(local.values())
            .flatten()
            .any(|k| k.split(' ').next() == Some("a"))
    {
        let ask = entries
            .iter_mut()
            .find(|b| b.command == Command::Explore("instruction"))
            .unwrap();
        ask.keys.insert(0, "a".into());
    }
    for (label, keys) in settings.bindings.iter().chain(local) {
        let Some(b) = entries
            .iter_mut()
            .find(|b| b.label.eq_ignore_ascii_case(label))
        else {
            return Err(format!("Unknown command: {label}"));
        };
        b.keys.clone_from(keys);
    }
    let mut used: Vec<(&str, &str)> = Vec::new();
    for b in &mut entries {
        if (repositories && b.command == Command::MarkReview)
            || (!repositories && b.command == Command::ToggleOwner)
        {
            b.keys.clear();
        }
    }
    if let Some(assigned) = shortcuts.get(scope) {
        for b in &mut entries {
            if let Some(key) = assigned.get(b.label) {
                if matches!(key.as_str(), "Esc" | "w" | "v" | "V" | "H") || key.contains(' ') {
                    return Err(format!("Reserved shortcut: {key}"));
                }
                b.keys.retain(|k| k != key);
                b.keys.insert(0, key.clone());
            }
        }
    }
    for b in &entries {
        if b.command == Command::Palette && b.keys.is_empty() {
            return Err("Keep a Commands shortcut".into());
        }
        for key in &b.keys {
            if key.split(' ').any(|part| !supported(part)) {
                return Err(format!(
                    "Unsupported or ambiguous key: {key} for {}",
                    b.label
                ));
            }
            if settings.preset == Preset::Vim && key.starts_with(|c: char| c.is_ascii_digit()) {
                return Err("Vim reserves leading digits for counts".into());
            }
            for &(other, label) in &used {
                if other == key
                    || other.starts_with(&format!("{key} "))
                    || key.starts_with(&format!("{other} "))
                {
                    return Err(format!("Conflicting {key}: {label} and {}", b.label));
                }
            }
            used.push((key, b.label));
        }
    }
    Ok(entries)
}

fn supported(key: &str) -> bool {
    if matches!(key, "Ctrl+Alt+F" | "Ctrl+Shift+F") {
        return true;
    }
    if matches!(
        key,
        "Space"
            | "Enter"
            | "Esc"
            | "Tab"
            | "Up"
            | "Down"
            | "Left"
            | "Right"
            | "F3"
            | "Shift+F3"
            | "F5"
    ) {
        return true;
    }
    if let Some([c]) = key.strip_prefix("Ctrl+").map(str::as_bytes) {
        return c.is_ascii_uppercase() && !matches!(c, b'I' | b'M' | b'H' | b'J');
    }
    key.len() == 1 && key.as_bytes()[0].is_ascii_graphic()
}
