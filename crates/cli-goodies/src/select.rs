use std::fmt::Display;

use crate::thread::run_in_stdio_thread;

pub fn select<T: Display + Send + 'static>(
    message: &str,
    options: Vec<T>,
    initial_index: Option<usize>,
) -> anyhow::Result<(T, usize)> {
    let message = message.to_string();

    run_in_stdio_thread(move || {
        let mut select = inquire::Select::new(&message, options);
        if let Some(index) = initial_index {
            select = select.with_starting_cursor(index);
        }
        let result = select.raw_prompt();
        let _ = crossterm::terminal::disable_raw_mode();
        let result = result?;
        Ok((result.value, result.index))
    })
    .ok_or(anyhow::anyhow!(
        "Can't interactively select an item in a non-TTY stdin/stdout/stderr"
    ))?
}
