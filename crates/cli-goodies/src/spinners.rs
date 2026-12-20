use std::collections::HashSet;

use rand::seq::IndexedRandom;

#[derive(Clone, Copy)]
pub enum SpinnerType {
    Upload,
    Download,
    WasmOpt,
    Resize,
    Compile,
    Linking,
    Wrapp,
    Misc,
}

impl SpinnerType {
    pub(crate) fn to_impl(&self) -> Box<dyn ISpinner> {
        match self {
            SpinnerType::Upload => {
                Box::new(SimpleSpinner::new(&["  ", "⢀⡀", "⡠⢄", "⠔⠢", "⠊⠑", "⠁⠈"]))
            }
            SpinnerType::Download => {
                Box::new(SimpleSpinner::new(&["  ", "⠈⠁", "⠑⠊", "⠢⠔", "⢄⡠", "⡀⢀"]))
            }
            SpinnerType::WasmOpt => Box::new(WasmOptSpinner::new()),
            SpinnerType::Resize => Box::new(ResizeSpinner::new()),
            SpinnerType::Compile => Box::new(CompileSpinner::new()),
            SpinnerType::Misc | SpinnerType::Wrapp | SpinnerType::Linking => {
                Box::new(SimpleSpinner::new(&[
                    "⠀⠱", "⠀⡰", "⢀⡠", "⢄⡀", "⢆⠀", "⠎⠀", "⠊⠁", "⠈⠑",
                ]))
            }
        }
    }
}

pub trait ISpinner {
    fn increment(&mut self);
    fn text(&mut self) -> String;
}

pub struct SimpleSpinner {
    data: &'static [&'static str],
    stage: usize,
}

impl SimpleSpinner {
    fn new(data: &'static [&'static str]) -> Self {
        Self { data, stage: 0 }
    }
}

impl ISpinner for SimpleSpinner {
    fn increment(&mut self) {
        self.stage += 1;
        self.stage = self.stage % self.data.len();
    }

    fn text(&mut self) -> String {
        let symbol = self.data[self.stage];
        symbol.to_string()
    }
}

pub struct WasmOptSpinner {
    to_center: bool,
    pending_squares: HashSet<u8>,
}

impl WasmOptSpinner {
    fn new() -> Self {
        Self {
            to_center: true,
            pending_squares: HashSet::new(),
        }
    }
}

impl ISpinner for WasmOptSpinner {
    fn increment(&mut self) {
        if self.pending_squares.is_empty() {
            for i in 0..8 {
                self.pending_squares.insert(i);
            }
            self.to_center = !self.to_center
        }
        self.pending_squares.remove(
            self.pending_squares
                .iter()
                .copied()
                .collect::<Vec<_>>()
                .choose(&mut rand::rng())
                .unwrap(),
        );
    }

    fn text(&mut self) -> String {
        let mut braille = BraillePair::new();
        for y in 0..4 {
            braille.set(
                if self.pending_squares.contains(&y) ^ self.to_center {
                    0
                } else {
                    1
                },
                y,
                true,
            );
            braille.set(
                if self.pending_squares.contains(&(y + 4)) ^ self.to_center {
                    3
                } else {
                    2
                },
                y,
                true,
            );
        }
        braille.to_text()
    }
}

pub struct ResizeSpinner {
    to_center: bool,
    pending_sides: HashSet<u8>,
}

impl ResizeSpinner {
    fn new() -> Self {
        Self {
            to_center: true,
            pending_sides: HashSet::new(),
        }
    }
}

impl ISpinner for ResizeSpinner {
    fn increment(&mut self) {
        if self.pending_sides.is_empty() {
            for i in 0..4 {
                self.pending_sides.insert(i);
            }
            self.to_center = !self.to_center
        } else if self.pending_sides.contains(&0) && !self.pending_sides.contains(&1) {
            self.pending_sides.remove(&0);
        } else if self.pending_sides.contains(&1) && !self.pending_sides.contains(&0) {
            self.pending_sides.remove(&1);
        } else if self.pending_sides.contains(&2) && !self.pending_sides.contains(&3) {
            self.pending_sides.remove(&2);
        } else if self.pending_sides.contains(&3) && !self.pending_sides.contains(&2) {
            self.pending_sides.remove(&3);
        } else {
            self.pending_sides.remove(
                self.pending_sides
                    .iter()
                    .copied()
                    .collect::<Vec<_>>()
                    .choose(&mut rand::rng())
                    .unwrap(),
            );
        }
    }

    fn text(&mut self) -> String {
        let min_x_expanded = self.pending_sides.contains(&0) ^ self.to_center;
        let max_x_expanded = self.pending_sides.contains(&1) ^ self.to_center;
        let min_y_expanded = self.pending_sides.contains(&2) ^ self.to_center;
        let max_y_expanded = self.pending_sides.contains(&3) ^ self.to_center;

        let min_x = if min_x_expanded { 0 } else { 1 };
        let max_x = if max_x_expanded { 4 } else { 3 };
        let min_y = if min_y_expanded { 0 } else { 1 };
        let max_y = if max_y_expanded { 4 } else { 3 };

        let mut braille = BraillePair::new();

        for x in min_x..max_x {
            for y in min_y..max_y {
                braille.set(x, y, true);
            }
        }

        braille.to_text()
    }
}

pub struct CompileSpinner {
    state: u16,
}

impl CompileSpinner {
    fn new() -> Self {
        Self { state: 0 }
    }
}

impl ISpinner for CompileSpinner {
    fn increment(&mut self) {
        for _ in 0..4 {
            self.state ^= 1u16 << (rand::random::<u8>() % 16);
        }
    }

    fn text(&mut self) -> String {
        let mut braille = BraillePair::new();

        for i in 0..16 {
            braille.set(i % 4, i / 4, ((self.state >> i) & 1) == 1);
        }

        braille.to_text()
    }
}

struct BraillePair {
    left: i32,
    right: i32,
}

impl BraillePair {
    fn new() -> Self {
        Self { left: 0, right: 0 }
    }

    fn set(&mut self, mut x: u8, y: u8, enabled: bool) {
        debug_assert!(x < 4);
        debug_assert!(y < 4);
        let sym = if x < 2 {
            &mut self.left
        } else {
            x -= 2;
            &mut self.right
        };
        let bit = braille_bit(y + 4 * x);
        *sym |= bit;
        if !enabled {
            *sym ^= bit
        }
    }

    fn to_text(&self) -> String {
        let left_char = unsafe { char::from_u32_unchecked('⠀' as u32 + self.left as u32) };
        let right_char = unsafe { char::from_u32_unchecked('⠀' as u32 + self.right as u32) };

        [left_char, right_char].iter().collect()
    }
}

fn braille_bit(index: u8) -> i32 {
    1 << match index {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 6,
        4 => 3,
        5 => 4,
        6 => 5,
        7 => 7,
        _ => unreachable!(),
    }
}
