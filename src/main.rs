//! Ipoh keeps habits, money, boards and notes in text files, and shows them in
//! the terminal.
//!
//! - `habits`, `money`, `boards`, `notes`, `review` and `graph` hold the data,
//!   `files` reads and writes it, and `sync` runs git.
//! - `config` holds the settings, and how they are changed and combined.
//! - `app` is the state of the open app and what keys and clicks do, with one
//!   module for each screen. `keys` and `input` are what those share.
//! - `ui` draws it, also with one module for each screen.
//! - `editor` and `markdown` are the text of a note.
//! - `cli` has the commands for a shell.

mod app;
mod boards;
mod cli;
mod config;
mod editor;
mod files;
mod graph;
mod habits;
mod input;
mod keys;
mod markdown;
mod money;
mod notes;
mod review;
mod sync;
mod terminal;
mod ui;

use std::process::ExitCode;
use std::{env, panic};

use app::App;
use config::Config;
use jiff::ZonedDateTime;
use sync::Repo;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ipoh: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    // Load everything before touching the terminal, so errors print normally.
    let path = Config::path()?;
    let config = Config::load(&path)?;
    let arguments: Vec<String> = env::args().skip(1).collect();
    if !arguments.is_empty() {
        let today = ZonedDateTime::now().date();
        println!("{}", cli::run(&config, today, &arguments)?);
        return Ok(());
    }
    let mut app = App::load(config, path)?;
    app.offer_setup();
    // ratatui::run restores the terminal on exit and on panic, except the mouse
    // and pasting.
    let config = ratatui::run(|screen| {
        let hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            terminal::disable_input().ok();
            hook(info);
        }));
        terminal::enable_input()?;
        let result = app.run(screen);
        terminal::disable_input()?;
        result
    })
    .map_err(|error| error.to_string())?;
    if config.auto_sync {
        println!("同期中 syncing…");
        println!("{}", Repo::new(&config.data_dir).sync()?.text());
    }
    Ok(())
}
