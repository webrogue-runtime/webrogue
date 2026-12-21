use std::{
    debug_assert_matches,
    io::stderr,
    sync::Arc,
    time::{Duration, Instant},
};

use crossterm::terminal::ClearType;

use crate::{SpinnerType, spinners::ISpinner, thread::Command, write_raw_stderr};

pub struct StepInner {
    pub label: String,
    pub started: Instant,
    pub spinner: SpinnerType,
}

impl Step {
    pub(crate) fn new(label: String, spinner: SpinnerType) -> Self {
        Self(Arc::new(StepInner {
            label,
            started: Instant::now(),
            spinner,
        }))
    }

    pub fn report_progress(&self, progress: f32) {
        Command::ReportStepProgress(self.clone(), progress).dispatch_async();
    }
}

#[derive(Clone)]
pub struct Step(pub(crate) Arc<StepInner>);

#[derive(Debug)]
enum SteppingPhase {
    NoTTYInitial,
    NoTTYSameLine,
    NoTTYNewline,
    TTYInitial,
    TTYSameLineUninterrupted,
    TTYSameLineInterrupted,
    TTYNewline,
}

pub struct SteppingState {
    phase: SteppingPhase,
    steps: Vec<Step>,
    spinner: Box<dyn ISpinner>,
    progress: f32,
    pending_progress: Option<f32>,
    last_stage_increment_time: Instant,
}

impl SteppingState {
    pub fn new(is_tty: bool) -> Self {
        Self {
            phase: if is_tty {
                SteppingPhase::TTYInitial
            } else {
                SteppingPhase::NoTTYInitial
            },
            steps: Vec::new(),
            spinner: SpinnerType::Misc.make_impl(),
            progress: 0.0,
            pending_progress: None,
            last_stage_increment_time: Instant::now(),
        }
    }

    pub fn start(&mut self, step: Step) {
        let is_first = self.steps.is_empty();
        if is_first {
            self.spinner = step.0.spinner.make_impl();
        }
        self.steps.push(step);
        if is_first {
            debug_assert_matches!(
                self.phase,
                SteppingPhase::NoTTYInitial | SteppingPhase::TTYInitial
            );
            self.update();
        }
    }

    pub fn update(&mut self) {
        if STAGE_INCREMENT_INTERVAL
            .saturating_sub(self.last_stage_increment_time.elapsed())
            .is_zero()
        {
            self.last_stage_increment_time = Instant::now();
            self.spinner.increment();
        }

        let Some(first_step) = self.steps.first().cloned() else {
            return;
        };

        match self.phase {
            SteppingPhase::NoTTYInitial => {
                write_raw_stderr(&format!("{}...", first_step.0.label));
                self.phase = SteppingPhase::NoTTYSameLine;
            }
            SteppingPhase::NoTTYSameLine => {
                let progress_text = self.get_progress_text();
                if !progress_text.is_empty() {
                    write_raw_stderr(&progress_text);
                    self.phase = SteppingPhase::NoTTYSameLine;
                }
            }
            SteppingPhase::NoTTYNewline => {
                let progress_text = self.get_progress_text();
                if !progress_text.is_empty() {
                    write_raw_stderr(&format!("{}...{}", first_step.0.label, progress_text));
                    self.phase = SteppingPhase::NoTTYSameLine;
                }
            }
            SteppingPhase::TTYInitial => {
                let _ = crossterm::terminal::enable_raw_mode();
                let mut stderr = stderr().lock();
                let _ = crossterm::execute!(
                    stderr,
                    crossterm::style::Print(format!(
                        "{} {}...{}",
                        self.spinner.text(),
                        truncate_step_label_to_tty(&first_step.0.label),
                        self.get_progress_text(),
                    ))
                );
                drop(stderr);
                let _ = crossterm::terminal::disable_raw_mode();
                self.phase = SteppingPhase::TTYSameLineUninterrupted;
            }
            SteppingPhase::TTYNewline => {
                let _ = crossterm::terminal::enable_raw_mode();
                let mut stderr = stderr().lock();
                let _ = crossterm::execute!(
                    stderr,
                    crossterm::style::Print(format!(
                        "{} {}...{}",
                        self.spinner.text(),
                        truncate_step_label_to_tty(&first_step.0.label),
                        self.get_progress_text(),
                    ))
                );
                drop(stderr);
                let _ = crossterm::terminal::disable_raw_mode();
                self.phase = SteppingPhase::TTYSameLineInterrupted;
            }
            SteppingPhase::TTYSameLineUninterrupted | SteppingPhase::TTYSameLineInterrupted => {
                let _ = crossterm::terminal::enable_raw_mode();

                let truncated_label = truncate_step_label_to_tty(&first_step.0.label);
                let progress_text = self.get_progress_text();

                let mut stderr = stderr().lock();
                let _ = crossterm::execute!(
                    stderr,
                    crossterm::cursor::MoveToColumn(0),
                    crossterm::style::Print(self.spinner.text()),
                    crossterm::cursor::MoveToColumn((3 + truncated_label.len() + 3) as u16),
                    crossterm::style::Print(progress_text.as_str()),
                    crossterm::cursor::MoveToColumn(
                        (3 + truncated_label.len() + 3 + progress_text.len()) as u16
                    ),
                );
                drop(stderr);
                let _ = crossterm::terminal::disable_raw_mode();
            }
        }

        // if !self.is_last_label_matches {
        //     if self.is_tty {
        //         let _ = crossterm::terminal::enable_raw_mode();
        //         let mut stderr = stderr().lock();
        //         let _ = crossterm::execute!(
        //             stderr,
        //             crossterm::style::Print(format!(
        //                 "{} {}...{}",
        //                 self.spinner.text(),
        //                 truncate_step_label_to_tty(&first_step.0.label),
        //                 self.get_progress_text(),
        //             ))
        //         );
        //         drop(stderr);
        //         let _ = crossterm::terminal::disable_raw_mode();
        //     } else {
        //         let progress_text = self.get_progress_text();
        //         write_raw_stderr(&format!("{}...{}", first_step.0.label, &progress_text,));
        //         self.was_interrupted = false;
        //     }
        //     self.is_last_label_matches = true;
        // } else {
        //     if self.is_tty {
        //         let _ = crossterm::terminal::enable_raw_mode();

        //         let truncated_label = truncate_step_label_to_tty(&first_step.0.label);
        //         let progress_text = self.get_progress_text();

        //         let mut stderr = stderr().lock();
        //         let _ = crossterm::execute!(
        //             stderr,
        //             crossterm::cursor::MoveToColumn(0),
        //             crossterm::style::Print(self.spinner.text()),
        //             crossterm::cursor::MoveToColumn((3 + truncated_label.len() + 3) as u16),
        //             crossterm::style::Print(progress_text.as_str()),
        //             crossterm::cursor::MoveToColumn(
        //                 (3 + truncated_label.len() + 3 + progress_text.len()) as u16
        //             ),
        //         );
        //         drop(stderr);
        //         let _ = crossterm::terminal::disable_raw_mode();
        //     } else {
        //         let progress_text = self.get_progress_text();
        //         if !progress_text.is_empty() {
        //             write_raw_stderr(&progress_text);
        //         }
        //     }
        // }
    }

    pub fn stop(&mut self, step: Step, success: bool) {
        let is_first_step = self
            .steps
            .first()
            .is_some_and(|first_step| Arc::ptr_eq(&step.0, &first_step.0));

        self.steps = self
            .steps
            .clone()
            .into_iter()
            .filter(|other| !Arc::ptr_eq(&step.0, &other.0))
            .collect();

        if !is_first_step {
            return;
        }

        self.progress = 0.0;
        self.pending_progress = None;

        let time = format!("{:.2}", step.0.started.elapsed().as_secs_f32());

        let status_label = format!("{} in {}", if success { "done" } else { "failed" }, time,);

        // if self.is_tty {
        //     let _ = crossterm::terminal::enable_raw_mode();
        //     let mut stderr = stderr().lock();
        //     let _ = crossterm::execute!(
        //         stderr,
        //         crossterm::cursor::MoveToColumn(0),
        //         crossterm::style::Print(format!(
        //             " {} {}...{}",
        //             if success { "✓" } else { "✗" },
        //             truncate_step_label_to_tty(&step.0.label),
        //             status_label
        //         )),
        //         crossterm::cursor::MoveToColumn(0),
        //     );
        //     drop(stderr);
        //     let _ = crossterm::terminal::disable_raw_mode();
        //     write_raw_stderr("\n");
        // } else {
        //     if self.was_interrupted {
        //         write_raw_stderr(&format!("{}...{}\n", &step.0.label, status_label))
        //     } else {
        //         write_raw_stderr(&format!("{}\n", status_label))
        //     }
        // }
        // self.is_last_label_matches = false;
        // self.was_interrupted = true;

        match self.phase {
            SteppingPhase::NoTTYInitial => todo!(),
            SteppingPhase::NoTTYSameLine => {
                write_raw_stderr(&format!("{}\n", status_label));
                self.phase = SteppingPhase::NoTTYInitial;
            }
            SteppingPhase::NoTTYNewline => {
                write_raw_stderr(&format!("{}...{}\n", step.0.label, status_label));
                self.phase = SteppingPhase::NoTTYInitial;
            }
            SteppingPhase::TTYInitial => todo!(),
            SteppingPhase::TTYNewline
            | SteppingPhase::TTYSameLineUninterrupted
            | SteppingPhase::TTYSameLineInterrupted => {
                let _ = crossterm::terminal::enable_raw_mode();
                let mut stderr = stderr().lock();
                let _ = crossterm::execute!(
                    stderr,
                    crossterm::cursor::MoveToColumn(0),
                    crossterm::style::Print(format!(
                        " {} {}...{}",
                        if success { "✓" } else { "✗" },
                        truncate_step_label_to_tty(&step.0.label),
                        status_label
                    )),
                    crossterm::cursor::MoveToColumn(0),
                );
                drop(stderr);
                let _ = crossterm::terminal::disable_raw_mode();
                write_raw_stderr("\n");
                self.phase = SteppingPhase::TTYInitial;
            }
        }
    }

    pub fn needs_update_in(&self) -> Option<Duration> {
        if self.steps.is_empty() {
            return None;
        }
        if self.pending_progress.is_some() {
            return Some(Duration::ZERO);
        }
        match self.phase {
            SteppingPhase::NoTTYInitial
            | SteppingPhase::NoTTYSameLine
            | SteppingPhase::NoTTYNewline => None,
            SteppingPhase::TTYNewline => Some(Duration::ZERO),
            SteppingPhase::TTYInitial
            | SteppingPhase::TTYSameLineUninterrupted
            | SteppingPhase::TTYSameLineInterrupted => Some(
                STAGE_INCREMENT_INTERVAL.saturating_sub(self.last_stage_increment_time.elapsed()),
            ),
        }
    }

    pub fn interrupt(&mut self) {
        if self.steps.is_empty() {
            return;
        }

        match self.phase {
            SteppingPhase::NoTTYInitial => todo!(),
            SteppingPhase::NoTTYSameLine => {
                write_raw_stderr("\n");
                self.phase = SteppingPhase::NoTTYNewline;
            }
            SteppingPhase::NoTTYNewline => {}
            SteppingPhase::TTYInitial => todo!(),
            SteppingPhase::TTYSameLineUninterrupted => {
                let _ = crossterm::terminal::enable_raw_mode();
                let mut stderr = stderr().lock();
                let _ = crossterm::execute!(
                    stderr,
                    crossterm::cursor::MoveToColumn(0),
                    crossterm::style::Print("  ")
                );
                drop(stderr);
                let _ = crossterm::terminal::disable_raw_mode();
                write_raw_stderr("\n");
                self.phase = SteppingPhase::TTYNewline;
            }
            SteppingPhase::TTYSameLineInterrupted => {
                let _ = crossterm::terminal::enable_raw_mode();
                let mut stderr = stderr().lock();
                let _ = crossterm::execute!(
                    stderr,
                    crossterm::cursor::MoveToColumn(0),
                    crossterm::terminal::Clear(ClearType::CurrentLine),
                    crossterm::cursor::MoveToColumn(0),
                );
                drop(stderr);
                let _ = crossterm::terminal::disable_raw_mode();
                self.phase = SteppingPhase::TTYNewline;
            }
            SteppingPhase::TTYNewline => {}
        }

        // let was_interrupted = self.was_interrupted;

        // if !self.is_last_label_matches {
        //     return;
        // }
        // if self.is_tty {
        //     if was_interrupted {
        //         let _ = crossterm::terminal::enable_raw_mode();
        //         let mut stderr = stderr().lock();
        //         let _ = crossterm::execute!(
        //             stderr,
        //             crossterm::cursor::MoveToColumn(0),
        //             crossterm::terminal::Clear(ClearType::CurrentLine),
        //             crossterm::cursor::MoveToColumn(0),
        //         );
        //         drop(stderr);
        //         let _ = crossterm::terminal::disable_raw_mode();
        //     } else {
        //         let _ = crossterm::terminal::enable_raw_mode();
        //         let mut stderr = stderr().lock();
        //         let _ = crossterm::execute!(
        //             stderr,
        //             crossterm::cursor::MoveToColumn(0),
        //             crossterm::style::Print("  ")
        //         );
        //         drop(stderr);
        //         let _ = crossterm::terminal::disable_raw_mode();
        //         write_raw_stderr("\n");
        //     }
        // } else {
        //     if !was_interrupted {
        //         write_raw_stderr("\n");
        //     }
        // }

        // self.was_interrupted = true;
    }

    pub fn report_progress(&mut self, step: &Step, progress: f32) {
        if self
            .steps
            .first()
            .is_some_and(|first_step| Arc::ptr_eq(&step.0, &first_step.0))
        {
            self.pending_progress = Some(progress)
        }
    }

    fn get_progress_text(&mut self) -> String {
        match self.phase {
            SteppingPhase::NoTTYInitial
            | SteppingPhase::NoTTYSameLine
            | SteppingPhase::NoTTYNewline => {
                let Some(pending_progress) = self.pending_progress.take() else {
                    return "".to_string();
                };
                if (pending_progress * 10.0).floor() != (self.progress * 10.0).floor() {
                    self.progress = pending_progress;
                    format!("{}...", progress_text(self.progress))
                } else {
                    "".to_string()
                }
            }
            SteppingPhase::TTYInitial
            | SteppingPhase::TTYSameLineUninterrupted
            | SteppingPhase::TTYSameLineInterrupted
            | SteppingPhase::TTYNewline => {
                if let Some(pending_progress) = self.pending_progress.take()
                    && pending_progress > self.progress
                {
                    self.progress = pending_progress;
                }
                progress_text(self.progress)
            }
        }
    }
}

fn truncate_step_label_to_tty(visible_label: &str) -> String {
    crossterm::terminal::size()
        .map(|(width, _)| {
            visible_label
                .chars()
                .take(((width - 19) as f32 * 0.9) as usize)
                .collect()
        })
        .unwrap_or(visible_label.to_string())
}

fn progress_text(progress: f32) -> String {
    if progress < 0.01 {
        return "".to_string();
    }
    if progress > 0.99 {
        return "99%".to_string();
    }
    format!("{:2.0}%", (progress * 100.0).round())
}

const STAGE_INCREMENT_INTERVAL: Duration = Duration::from_millis(120);
