use std::io::{IsTerminal as _, stderr, stdin, stdout};

use crossterm::style::{ContentStyle, Stylize as _};

use crate::{
    JsonApiResponse, MessageLevel, Step, is_json_api_enabled, stepping::SteppingState,
    write_raw_stderr,
};

pub enum Command {
    PrintMessage(MessageLevel, String),
    PrintRawError(String),
    StartStep(Step),
    StopStep(Step, bool),
    ReportStepProgress(Step, f32),
    RunCodeWithTTY(Box<dyn FnOnce() + Send>),
}

impl Command {
    pub fn dispatch(self) {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        COMMAND_SENDER.send((self, Some(tx))).unwrap();
        let _ = rx.recv();
    }

    pub fn dispatch_async(self) {
        COMMAND_SENDER.send((self, None)).unwrap();
    }
}

lazy_static::lazy_static! {
    static ref COMMAND_SENDER: std::sync::mpsc::Sender<(Command, Option<std::sync::mpsc::Sender<()>>)> = {
        let (tx, rx) = std::sync::mpsc::channel::<(Command, Option<std::sync::mpsc::Sender<()>>)>();
        std::thread::Builder::new().name("cli-goodies".to_string()).spawn(move || {
            run_thread(rx)
        }).unwrap();
        tx
    };
}

pub fn run_thread(
    rx: std::sync::mpsc::Receiver<(Command, Option<std::sync::mpsc::Sender<()>>)>,
) -> ! {
    let is_tty = stdin().is_terminal() && stdout().is_terminal() && stderr().is_terminal();

    if is_tty {
        // TODO use update_hook when it is standardized
        // https://github.com/rust-lang/rust/issues/92649
        let old_handler = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !is_json_api_enabled() {
                let _ = crossterm::terminal::disable_raw_mode();
            }
            old_handler(info)
        }));
    }

    let mut stepping_stage = SteppingState::new(is_tty);

    loop {
        let command = if let Some(to_sleep) = stepping_stage.needs_update_in() {
            rx.recv_timeout(to_sleep).ok()
        } else {
            rx.recv().ok()
        };

        if is_json_api_enabled() {
            if let Some((command, done_tx)) = command {
                match command {
                    Command::PrintMessage(level, message) => JsonApiResponse::Message {
                        level,
                        text: message,
                    }
                    .write(),
                    Command::PrintRawError(message) => JsonApiResponse::Message {
                        level: MessageLevel::Error,
                        text: message,
                    }
                    .write(),
                    Command::StartStep(step) => JsonApiResponse::Step {
                        text: step.0.label.clone(),
                    }
                    .write(),
                    Command::ReportStepProgress(_, _) => {}
                    Command::StopStep(_, _) => {}
                    Command::RunCodeWithTTY(_) => {}
                }

                if let Some(done_tx) = done_tx {
                    let _ = done_tx.send(());
                }
            }
        } else {
            if let Some((command, done_tx)) = command {
                match command {
                    Command::PrintMessage(level, message) => {
                        stepping_stage.interrupt();

                        let (label, label_style) = match level {
                            MessageLevel::Note => ("note", ContentStyle::new().cyan()),
                            MessageLevel::Warning => {
                                ("warning", ContentStyle::new().yellow().bold())
                            }
                            MessageLevel::Error => ("error", ContentStyle::new().red().bold()),
                        };

                        if is_tty {
                            let mut stderr = stderr().lock();
                            let _ = crossterm::execute!(
                                stderr,
                                crossterm::style::PrintStyledContent(
                                    crossterm::style::StyledContent::new(label_style, label)
                                ),
                                crossterm::style::Print(format!(": {}\n", message))
                            );
                        } else {
                            write_raw_stderr(&format!("{}: {}\n", label, message));
                        }
                    }
                    Command::PrintRawError(message) => {
                        stepping_stage.interrupt();
                        if is_tty {
                            let _ = crossterm::execute!(
                                stderr().lock(),
                                crossterm::style::PrintStyledContent(
                                    crossterm::style::StyledContent::new(
                                        crossterm::style::ContentStyle::new().red(),
                                        message,
                                    )
                                ),
                                crossterm::cursor::MoveToNextLine(1)
                            );
                        } else {
                            write_raw_stderr(&format!("{}\n", message));
                        }
                    }
                    Command::StartStep(step) => {
                        stepping_stage.start(step);
                    }
                    Command::ReportStepProgress(step, progress) => {
                        stepping_stage.report_progress(&step, progress);
                    }
                    Command::StopStep(step, success) => {
                        stepping_stage.stop(step, success);
                    }
                    Command::RunCodeWithTTY(code) => {
                        stepping_stage.interrupt();
                        if is_tty {
                            (code)()
                        }
                    }
                }

                if let Some(done_tx) = done_tx {
                    let _ = done_tx.send(());
                }
            }
        }

        if stepping_stage
            .needs_update_in()
            .is_some_and(|time| time.is_zero())
        {
            stepping_stage.update();
        }
    }
}

pub fn run_in_stdio_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done_tx, done_rx) = std::sync::mpsc::channel::<T>();
    let wrapped_f = move || {
        done_tx.send((f)()).unwrap();
    };
    Command::RunCodeWithTTY(Box::new(wrapped_f)).dispatch();
    done_rx.recv().ok()
}
