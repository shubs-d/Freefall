//! `freefall notes`: view, edit, and delete per-app Markdown notes (Section 4.9 & R7).

use clap::Subcommand;
use freefall_core::{AppNotesStore, AppPaths};
use std::io::Write;

#[derive(Debug, Subcommand)]
pub enum NotesAction {
    /// List all stored per-app Markdown notes.
    List,
    /// Show the Markdown notes stored for `<app>`.
    Show { app: String },
    /// Append a bullet note (or overwrite with `--replace`) for `<app>`.
    Set {
        app: String,
        text: String,
        #[arg(long)]
        replace: bool,
    },
    /// Delete the stored notes for `<app>`.
    Delete { app: String },
}

pub fn exec(action: NotesAction) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let paths = AppPaths::detect()?;
    let store = AppNotesStore::new(paths.notes_dir());
    let mut out = std::io::stdout().lock();

    match action {
        NotesAction::List => {
            let entries = store.list()?;
            if entries.is_empty() {
                writeln!(out, "No per-app notes stored in {}", store.dir().display())?;
            } else {
                for e in entries {
                    writeln!(
                        out,
                        "  {:<24} {} ({} bytes)",
                        e.app,
                        e.path.display(),
                        e.content.len()
                    )?;
                }
            }
        }
        NotesAction::Show { app } => match store.load(&app)? {
            Some(md) => write!(out, "{md}")?,
            None => writeln!(out, "No notes found for '{app}'.")?,
        },
        NotesAction::Set { app, text, replace } => {
            let path = if replace {
                store.save(&app, &text)?
            } else {
                store.append_bullet(&app, &text)?
            };
            writeln!(out, "Saved note for '{app}' -> {}", path.display())?;
        }
        NotesAction::Delete { app } => {
            if store.delete(&app)? {
                writeln!(out, "Deleted notes for '{app}'.")?;
            } else {
                writeln!(out, "No notes existed for '{app}'.")?;
            }
        }
    }
    Ok(())
}
