use std::time::{Instant,Duration};

pub struct Progress {
    next: Instant,
}

impl Progress {
    pub fn new() -> Self {
        Self { next: Instant::now().into() }
    }
    #[inline]
    pub fn tick(&mut self, str: impl Fn() -> String) {
        let now = Instant::now();
        if now > self.next {
            eprint!("\x1b[0K ⏳ {}\r", str());
            self.next = now + Duration::from_millis(250);
        }
    }
    #[inline]
    pub fn clear(&self) { eprint!("\x1b[0K") }
}

