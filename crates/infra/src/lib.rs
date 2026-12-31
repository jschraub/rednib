use rednib_app::Inbox;
use rednib_core::Change;

pub struct Demo;

impl Inbox for Demo {
    fn changes(&self) -> Vec<Change> {
        [
            (418, "Preserve the cursor when switching files"),
            (407, "Retry interrupted object downloads"),
            (395, "Handle an empty response body"),
        ]
        .into_iter()
        .map(|(id, title)| Change {
            id,
            title: title.into(),
        })
        .collect()
    }
}
